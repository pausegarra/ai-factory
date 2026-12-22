use crate::context::factory::infrastructure::repositories::store::Store;
use crate::{AzureRateKey, AzureRepositoryScope, Result};
use anyhow::{ensure, Context};
use chrono::{DateTime, Duration, Utc};
use reqwest::{Method, Response, Url};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

#[derive(Default)]
struct RateWindow {
    monotonic_until: Option<Instant>,
    pending: Option<DateTime<Utc>>,
}

#[derive(Default)]
pub struct AzureRateState {
    windows: Mutex<HashMap<AzureRateKey, Arc<AsyncMutex<RateWindow>>>>,
}

pub struct AzureRequestPermit {
    key: AzureRateKey,
    window: OwnedMutexGuard<RateWindow>,
}

pub enum AzureRequestGate {
    Acquired(AzureRequestPermit),
    Deferred { resume_at: DateTime<Utc> },
}

pub enum AzureRateResponse {
    Response(Response),
    RateLimited { resume_at: DateTime<Utc> },
}

#[derive(Debug)]
pub struct AzureRateStoreUnavailable {
    pub resume_at: DateTime<Utc>,
}
impl std::fmt::Display for AzureRateStoreUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Azure DevOps rate limit storage unavailable")
    }
}
impl std::error::Error for AzureRateStoreUnavailable {}

#[derive(Clone, Debug)]
pub enum AzureReadRequest {
    Actor,
    Repository(AzureRepositoryScope),
    PrPage(AzureRepositoryScope, String, usize),
    Pr(AzureRepositoryScope, u64),
    RefPage(AzureRepositoryScope, String, Option<String>),
    WiqlPage(AzureRepositoryScope, u64),
    WorkItem(AzureRepositoryScope, u64),
    ItemStates(AzureRepositoryScope, String),
}

pub struct AzureReadResponse {
    pub body: Value,
    pub continuation: Option<String>,
}

pub enum AzurePollRead {
    Ready(AzureReadResponse),
    Deferred { resume_at: DateTime<Utc> },
}

pub struct AzureDevOps {
    token: String,
    base: Url,
    key: AzureRateKey,
    client: reqwest::Client,
    store: Arc<Store>,
    rate_state: Arc<AzureRateState>,
    source: Option<crate::SourceConnector>,
    read_deferrals: AtomicU64,
}

fn backoff() -> DateTime<Utc> {
    Utc::now() + Duration::milliseconds(300)
}

fn monotonic_deadline(window: &RateWindow) -> Option<DateTime<Utc>> {
    window
        .monotonic_until
        .and_then(|deadline| deadline.checked_duration_since(Instant::now()))
        .and_then(|remaining| Duration::from_std(remaining).ok())
        .and_then(|remaining| Utc::now().checked_add_signed(remaining))
}

fn update_monotonic(window: &mut RateWindow, deadline: DateTime<Utc>) {
    if let Ok(remaining) = (deadline - Utc::now()).to_std() {
        if let Some(until) = Instant::now().checked_add(remaining) {
            window.monotonic_until = Some(
                window
                    .monotonic_until
                    .map_or(until, |previous| previous.max(until)),
            );
        }
    }
}

impl AzureDevOps {
    pub fn with_base(
        token: &str,
        organization: &str,
        actor_id: &str,
        base: &str,
        store: Arc<Store>,
        rate_state: Arc<AzureRateState>,
    ) -> Result<Self> {
        ensure!(!token.trim().is_empty(), "Azure DevOps PAT is required");
        let base = Url::parse(base).map_err(|_| anyhow::anyhow!("Invalid Azure API base"))?;
        ensure!(
            base.username().is_empty()
                && base.password().is_none()
                && base.query().is_none()
                && base.fragment().is_none(),
            "Invalid Azure API base"
        );
        ensure!(
            base.scheme() == "https"
                || (base.scheme() == "http"
                    && matches!(base.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))),
            "Azure API requires HTTPS"
        );
        Ok(Self {
            token: token.into(),
            base,
            key: AzureRateKey::new(organization, actor_id)?,
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(30))
                .build()?,
            store,
            rate_state,
            source: None,
            read_deferrals: AtomicU64::new(0),
        })
    }

    pub(crate) fn for_source(mut self, source: &crate::SourceConnector) -> Self {
        let mut source = source.clone();
        source.token = None;
        self.source = Some(source);
        self
    }

    pub fn try_acquire_request(&self) -> Result<AzureRequestGate> {
        let window = {
            let mut windows = self.rate_state.windows.lock().unwrap();
            windows.retain(|_, window| {
                Arc::strong_count(window) > 1
                    || window.try_lock().map_or(true, |window| {
                        window.pending.is_some()
                            || window
                                .monotonic_until
                                .is_some_and(|until| until > Instant::now())
                    })
            });
            windows.entry(self.key.clone()).or_default().clone()
        };
        let Ok(mut window) = window.try_lock_owned() else {
            return Ok(AzureRequestGate::Deferred {
                resume_at: backoff(),
            });
        };
        if let Some(deadline) = window.pending {
            match self.store.extend_azure_rate_deadline(&self.key, deadline) {
                Ok(deadline) => {
                    window.pending = None;
                    update_monotonic(&mut window, deadline);
                }
                Err(_) => {
                    return Ok(AzureRequestGate::Deferred {
                        resume_at: deadline.max(backoff()),
                    })
                }
            }
        }
        let durable = match self.store.azure_rate_deadline(&self.key) {
            Ok(deadline) => deadline,
            Err(_) => {
                return Ok(AzureRequestGate::Deferred {
                    resume_at: monotonic_deadline(&window)
                        .unwrap_or_else(backoff)
                        .max(backoff()),
                })
            }
        };
        if let Some(deadline) = durable {
            update_monotonic(&mut window, deadline);
        }
        if let Some(resume_at) = durable
            .into_iter()
            .chain(monotonic_deadline(&window))
            .max()
            .filter(|deadline| *deadline > Utc::now())
        {
            return Ok(AzureRequestGate::Deferred { resume_at });
        }
        Ok(AzureRequestGate::Acquired(AzureRequestPermit {
            key: self.key.clone(),
            window,
        }))
    }

    pub(super) fn ensure_credential_free(&self, value: &str) -> Result<()> {
        use crate::context::factory::infrastructure::processes::agents::base64_basic;
        ensure!(
            !value.contains(&self.token)
                && !value.contains(&base64_basic(&format!(":{}", self.token)))
                && !value.contains(&base64_basic(&format!("x-access-token:{}", self.token)))
                && self.store.redact_cached(value) == value,
            "Azure request contains a configured credential"
        );
        Ok(())
    }

    fn validate_url_credentials(&self, url: &Url) -> Result<()> {
        self.ensure_credential_free(url.as_str())?;
        // URL encoding must not conceal a credential from the send boundary.
        let path = percent_encoding::percent_decode_str(url.path())
            .decode_utf8()
            .map_err(|_| AzureRequestNotSent)?;
        self.ensure_credential_free(&path)?;
        for (key, value) in url.query_pairs() {
            self.ensure_credential_free(&key)?;
            self.ensure_credential_free(&value)?;
        }
        Ok(())
    }

    pub(super) fn url(&self, segments: &[&str]) -> Result<Url> {
        self.ensure_credential_free(&self.key.organization)?;
        let mut url = self.base.clone();
        let mut path = url
            .path_segments_mut()
            .map_err(|_| anyhow::anyhow!("Invalid Azure API path"))?;
        path.pop_if_empty().push(&self.key.organization);
        for segment in segments {
            self.ensure_credential_free(segment)?;
            ensure!(
                !segment.is_empty() && *segment != "." && *segment != "..",
                "Invalid Azure API segment"
            );
            path.push(segment);
        }
        drop(path);
        Ok(url)
    }

    pub(crate) fn organization(&self) -> &str {
        &self.key.organization
    }

    pub(crate) fn current_token(&self) -> Result<&str> {
        if let Some(source) = &self.source {
            if !self
                .store
                .azure_source_token_is_current(source, &self.token)
                .map_err(|_| AzureRequestNotSent)?
            {
                return Err(AzureRequestNotSent.into());
            }
        }
        Ok(&self.token)
    }

    pub(crate) fn validate_event_current(&self, event: &crate::TriggerEvent) -> Result<()> {
        let settings = self
            .store
            .public_settings()
            .map_err(|_| AzureRequestNotSent)?;
        let current = settings
            .source_for_event(event)
            .map_err(|_| AzureRequestNotSent)?;
        if event.trigger_id == "new_issue"
            && self
                .source
                .as_ref()
                .is_some_and(|expected| expected.issue_title_prefix != current.issue_title_prefix)
        {
            return Err(AzureRequestNotSent.into());
        }
        Ok(())
    }

    pub(super) async fn send_acquired(
        &self,
        permit: AzureRequestPermit,
        method: Method,
        url: Url,
        body: Option<&Value>,
    ) -> Result<AzureRateResponse> {
        self.send_for_event(permit, method, url, body, None).await
    }

    pub(super) async fn send_for_event(
        &self,
        mut permit: AzureRequestPermit,
        method: Method,
        url: Url,
        body: Option<&Value>,
        event: Option<&crate::TriggerEvent>,
    ) -> Result<AzureRateResponse> {
        if permit.key != self.key
            || url.origin() != self.base.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path_segments().and_then(|mut segments| segments.next())
                != Some(self.key.organization.as_str())
        {
            return Err(AzureRequestNotSent.into());
        }
        self.validate_url_credentials(&url)
            .map_err(|_| AzureRequestNotSent)?;
        let token = self.current_token()?;
        if let Some(event) = event {
            self.validate_event_current(event)?;
        }
        let is_patch = method == Method::PATCH;
        let mut request = self.client.request(method, url).basic_auth("", Some(token));
        if let Some(body) = body {
            request = request.json(body);
            if is_patch {
                request =
                    request.header(reqwest::header::CONTENT_TYPE, "application/json-patch+json");
            }
        }
        let request = request.build().map_err(|_| AzureRequestNotSent)?;
        let response = self
            .client
            .execute(request)
            .await
            .map_err(|_| anyhow::anyhow!("Azure DevOps request failed"))?;
        let status = response.status();
        let seconds = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value >= 0);
        let seconds = seconds.or_else(|| (status.as_u16() == 429).then_some(60));
        let mut resume_at = None;
        if let Some(seconds) = seconds {
            let delay = Duration::try_seconds(seconds)
                .unwrap_or(Duration::MAX)
                .max(Duration::milliseconds(300));
            let deadline = Utc::now()
                .checked_add_signed(delay)
                .unwrap_or(DateTime::<Utc>::MAX_UTC);
            update_monotonic(&mut permit.window, deadline);
            let durable = match self.store.extend_azure_rate_deadline(&self.key, deadline) {
                Ok(deadline) => deadline,
                Err(_) => {
                    permit.window.pending = Some(deadline);
                    return Err(AzureRateStoreUnavailable {
                        resume_at: deadline,
                    }
                    .into());
                }
            };
            update_monotonic(&mut permit.window, durable);
            resume_at = Some(durable);
        }
        if status.as_u16() == 429 {
            return Ok(AzureRateResponse::RateLimited {
                resume_at: resume_at.unwrap_or_else(backoff),
            });
        }
        if !status.is_success() {
            return Err(AzureHttpStatus(status.as_u16()).into());
        }
        Ok(AzureRateResponse::Response(response))
    }

    fn read_url(&self, request: &AzureReadRequest) -> Result<Url> {
        if matches!(request, AzureReadRequest::Actor) {
            return self.url(&["_apis", "connectionData"]);
        }
        let wit = match request {
            AzureReadRequest::WiqlPage(scope, _) => Some((scope, "wiql")),
            AzureReadRequest::WorkItem(scope, _) => Some((scope, "workitems")),
            AzureReadRequest::ItemStates(scope, _) => Some((scope, "workitemtypes")),
            _ => None,
        };
        if let Some((scope, resource)) = wit {
            self.ensure_credential_free(&scope.project_id)?;
            let project_id = crate::azure_uuid(&scope.project_id)?;
            let mut url = self.url(&[&project_id, "_apis", "wit", resource])?;
            match request {
                AzureReadRequest::WiqlPage(..) => {
                    url.query_pairs_mut().append_pair("$top", "100");
                }
                AzureReadRequest::WorkItem(_, number) => {
                    ensure!(
                        *number > 0 && *number <= i32::MAX as u64,
                        "Invalid Work Item ID"
                    );
                    url.path_segments_mut().unwrap().push(&number.to_string());
                    url.query_pairs_mut().append_pair("$expand", "relations");
                }
                AzureReadRequest::ItemStates(_, kind) => {
                    self.ensure_credential_free(kind)?;
                    ensure!(
                        !kind.is_empty() && kind != "." && kind != "..",
                        "Invalid Work Item type"
                    );
                    url.path_segments_mut().unwrap().push(kind).push("states");
                }
                _ => unreachable!(),
            }
            url.query_pairs_mut().append_pair("api-version", "7.1");
            return Ok(url);
        }
        let scope = match request {
            AzureReadRequest::Repository(scope)
            | AzureReadRequest::PrPage(scope, ..)
            | AzureReadRequest::Pr(scope, ..)
            | AzureReadRequest::RefPage(scope, ..) => scope,
            _ => unreachable!(),
        };
        self.ensure_credential_free(&scope.project_id)?;
        self.ensure_credential_free(&scope.repository_id)?;
        let project_id = crate::azure_uuid(&scope.project_id)?;
        let repository_id = crate::azure_uuid(&scope.repository_id)?;
        let mut url = self.url(&[&project_id, "_apis", "git", "repositories", &repository_id])?;
        match request {
            AzureReadRequest::PrPage(_, reviewer, skip) => {
                self.ensure_credential_free(reviewer)?;
                let reviewer = crate::azure_uuid(reviewer)?;
                url.path_segments_mut().unwrap().push("pullrequests");
                url.query_pairs_mut()
                    .append_pair("searchCriteria.status", "active")
                    .append_pair("searchCriteria.reviewerId", &reviewer)
                    .append_pair("$top", "100")
                    .append_pair("$skip", &skip.to_string());
            }
            AzureReadRequest::Pr(_, number) => {
                ensure!(
                    *number > 0 && *number <= i32::MAX as u64,
                    "Invalid Azure PR number"
                );
                url.path_segments_mut()
                    .unwrap()
                    .push("pullrequests")
                    .push(&number.to_string());
                url.query_pairs_mut()
                    .append_pair("includeWorkItemRefs", "false");
            }
            AzureReadRequest::RefPage(_, reference, continuation) => {
                self.ensure_credential_free(reference)?;
                let branch = reference
                    .strip_prefix("refs/")
                    .context("Invalid Azure ref")?;
                url.path_segments_mut().unwrap().push("refs");
                url.query_pairs_mut().append_pair("filter", branch);
                if let Some(continuation) = continuation {
                    self.ensure_credential_free(continuation)?;
                    url.query_pairs_mut()
                        .append_pair("continuationToken", continuation);
                }
            }
            _ => {}
        }
        url.query_pairs_mut().append_pair("api-version", "7.1");
        Ok(url)
    }

    pub async fn poll_read(&self, request: &AzureReadRequest) -> Result<AzurePollRead> {
        let permit = match self.try_acquire_request()? {
            AzureRequestGate::Deferred { resume_at } => {
                return Ok(AzurePollRead::Deferred { resume_at })
            }
            AzureRequestGate::Acquired(permit) => permit,
        };
        let body = if let AzureReadRequest::WiqlPage(_, after) = request {
            Some(
                serde_json::json!({"query":format!("SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project AND [System.CreatedBy] = @Me AND [System.Id] > {after} ORDER BY [System.Id] ASC")}),
            )
        } else {
            None
        };
        let method = if body.is_some() {
            Method::POST
        } else {
            Method::GET
        };
        let response = match self
            .send_acquired(permit, method, self.read_url(request)?, body.as_ref())
            .await?
        {
            AzureRateResponse::RateLimited { resume_at } => {
                return Ok(AzurePollRead::Deferred { resume_at })
            }
            AzureRateResponse::Response(response) => response,
        };
        let continuation = response
            .headers()
            .get("x-ms-continuationtoken")
            .map(|value| value.to_str().map(str::to_owned))
            .transpose()
            .map_err(|_| anyhow::anyhow!("Invalid Azure continuation"))?;
        let body: Value = response
            .json()
            .await
            .map_err(|_| anyhow::anyhow!("Invalid Azure DevOps response"))?;
        if matches!(request, AzureReadRequest::Actor) {
            parse_actor(&body, &self.key.actor_id)?;
        }
        Ok(AzurePollRead::Ready(AzureReadResponse {
            body,
            continuation,
        }))
    }
}

pub fn parse_actor(response: &Value, expected: &str) -> Result<()> {
    for name in ["authenticatedUser", "authorizedUser"] {
        let actor = &response[name];
        ensure!(
            actor["id"]
                .as_str()
                .is_some_and(|id| id.eq_ignore_ascii_case(expected))
                && actor["isContainer"].as_bool() != Some(true)
                && actor["isActive"].as_bool() != Some(false),
            "Azure DevOps PAT identity does not match configured actor"
        );
    }
    Ok(())
}

impl AzureDevOps {
    pub async fn read(&self, request: &AzureReadRequest) -> Result<AzureReadResponse> {
        loop {
            match self.poll_read(request).await? {
                AzurePollRead::Ready(response) => return Ok(response),
                AzurePollRead::Deferred { resume_at } => {
                    self.read_deferrals.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep((resume_at - Utc::now()).to_std().unwrap_or_default()).await
                }
            }
        }
    }

    pub async fn ref_sha(&self, scope: &AzureRepositoryScope, reference: &str) -> Result<String> {
        self.optional_ref_sha(scope, reference)
            .await?
            .context("Azure branch reference absent")
    }
    pub(super) async fn optional_ref_sha(
        &self,
        scope: &AzureRepositoryScope,
        reference: &str,
    ) -> Result<Option<String>> {
        let mut continuation = None;
        let mut seen = std::collections::HashSet::new();
        let mut matched = None;
        loop {
            let response = self
                .read(&AzureReadRequest::RefPage(
                    scope.clone(),
                    reference.into(),
                    continuation.clone(),
                ))
                .await?;
            for row in collection_page(&response.body)? {
                if row["name"].as_str() == Some(reference) {
                    let sha = row["objectId"]
                        .as_str()
                        .filter(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
                        .context("Invalid Azure ref SHA")?;
                    ensure!(matched.is_none(), "Duplicate Azure ref");
                    matched = Some(sha.to_ascii_lowercase());
                }
            }
            if let Some(token) = response.continuation {
                ensure!(
                    seen.len() < 1000 && seen.insert(token.clone()),
                    "Azure ref pagination repeated"
                );
                continuation = Some(token);
            } else {
                return Ok(matched);
            }
        }
    }
}

#[derive(Debug)]
pub(super) struct AzureRequestNotSent;
impl std::fmt::Display for AzureRequestNotSent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Azure request not sent: credential changed or request invalid")
    }
}
impl std::error::Error for AzureRequestNotSent {}

pub(super) fn definitive_rejection(error: &anyhow::Error) -> bool {
    error.downcast_ref::<AzureRequestNotSent>().is_some()
        || error
            .downcast_ref::<AzureHttpStatus>()
            .is_some_and(|status| matches!(status.0, 400 | 401 | 403 | 404 | 429))
}

#[derive(Debug)]
pub(super) struct AzureHttpStatus(pub u16);
impl std::fmt::Display for AzureHttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Azure DevOps API returned HTTP {}", self.0)
    }
}
impl std::error::Error for AzureHttpStatus {}

pub(super) fn collection_page(body: &Value) -> Result<&Vec<Value>> {
    let rows = body["value"]
        .as_array()
        .context("Invalid Azure collection")?;
    ensure!(
        body.get("count")
            .is_none_or(|count| count.as_u64() == Some(rows.len() as u64)),
        "Invalid Azure collection count"
    );
    Ok(rows)
}

impl AzureDevOps {
    pub(super) async fn acquired(&self) -> Result<AzureRequestPermit> {
        loop {
            match self.try_acquire_request()? {
                AzureRequestGate::Acquired(permit) => return Ok(permit),
                AzureRequestGate::Deferred { resume_at } => {
                    self.read_deferrals.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep((resume_at - Utc::now()).to_std().unwrap_or_default()).await
                }
            }
        }
    }

    // A read-only validation must not combine observations separated by a
    // rate-gate wait. The initial read can wait safely before the snapshot starts.
    pub(super) async fn read_fresh<F, Fut, T>(
        &self,
        first: &AzureReadRequest,
        validate: F,
    ) -> Result<T>
    where
        F: Fn(AzureReadResponse) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let fresh = async {
            for _ in 0..3 {
                let initial = self.read(first).await?;
                let deferrals = self.read_deferrals.load(Ordering::Relaxed);
                let result = validate(initial).await?;
                if self.read_deferrals.load(Ordering::Relaxed) == deferrals {
                    return Ok(result);
                }
            }
            anyhow::bail!("Azure rate limit prevented fresh validation; retry later")
        };
        tokio::time::timeout(std::time::Duration::from_secs(60), fresh)
            .await
            .map_err(|_| anyhow::anyhow!("Azure validation timed out; retry later"))?
    }

    // A validation can span several reads. Restart it after any rate-gate
    // deferral inside those reads or before acquiring the mutation permit.
    pub(super) async fn acquire_validated<F, Fut, T>(
        &self,
        validate: F,
    ) -> Result<(AzureRequestPermit, T)>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let validate_with_permit = async {
            for attempt in 0..3 {
                let deferrals = self.read_deferrals.load(Ordering::Relaxed);
                let validated = validate().await?;
                match self.try_acquire_request()? {
                    AzureRequestGate::Acquired(permit) => {
                        if self.read_deferrals.load(Ordering::Relaxed) == deferrals {
                            return Ok((permit, validated));
                        }
                    }
                    AzureRequestGate::Deferred { resume_at } if attempt < 2 => {
                        tokio::time::sleep((resume_at - Utc::now()).to_std().unwrap_or_default())
                            .await;
                    }
                    AzureRequestGate::Deferred { .. } => break,
                }
            }
            anyhow::bail!("Azure rate limit prevented fresh publication validation; retry later")
        };
        tokio::time::timeout(std::time::Duration::from_secs(60), validate_with_permit)
            .await
            .map_err(|_| anyhow::anyhow!("Azure publication validation timed out; retry later"))?
    }

    pub(super) async fn get_collection(&self, url: Url) -> Result<Vec<Value>> {
        self.get_collection_observing(url, |_| Ok(())).await
    }

    pub(super) async fn get_collection_observing(
        &self,
        mut url: Url,
        mut observe_page: impl FnMut(&[Value]) -> Result<()>,
    ) -> Result<Vec<Value>> {
        let mut rows = Vec::new();
        let initial = url.clone();
        let mut seen = std::collections::HashSet::new();
        loop {
            let response = match self
                .send_acquired(self.acquired().await?, Method::GET, url.clone(), None)
                .await?
            {
                AzureRateResponse::Response(response) => response,
                AzureRateResponse::RateLimited { .. } => {
                    continue;
                }
            };
            let continuation = response
                .headers()
                .get("x-ms-continuationtoken")
                .map(|value| value.to_str().map(str::to_owned))
                .transpose()
                .map_err(|_| anyhow::anyhow!("Invalid Azure continuation"));
            let body: Value = response
                .json()
                .await
                .map_err(|_| anyhow::anyhow!("Invalid Azure collection"))?;
            let page = body["value"]
                .as_array()
                .context("Invalid Azure collection")?;
            observe_page(page)?;
            collection_page(&body)?;
            rows.extend(page.iter().cloned());
            match continuation? {
                Some(token) => {
                    ensure!(!token.trim().is_empty(), "Invalid Azure continuation");
                    self.ensure_credential_free(&token)?;
                    ensure!(
                        seen.len() < 1000 && seen.insert(token.clone()),
                        "Azure collection pagination repeated"
                    );
                    url = initial.clone();
                    url.query_pairs_mut()
                        .append_pair("continuationToken", &token);
                }
                None => return Ok(rows),
            }
        }
    }
}

impl AzureDevOps {
    pub(super) async fn json_request(
        &self,
        method: Method,
        url: Url,
        body: Option<&Value>,
    ) -> Result<Value> {
        loop {
            let response = self
                .send_acquired(self.acquired().await?, method.clone(), url.clone(), body)
                .await?;
            match response {
                AzureRateResponse::Response(response) => {
                    return response
                        .json()
                        .await
                        .map_err(|_| anyhow::anyhow!("Invalid Azure API response"))
                }
                AzureRateResponse::RateLimited { .. } if method == Method::GET => continue,
                AzureRateResponse::RateLimited { .. } => return Err(AzureHttpStatus(429).into()),
            }
        }
    }
}
