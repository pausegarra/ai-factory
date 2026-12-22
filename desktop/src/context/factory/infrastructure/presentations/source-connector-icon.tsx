import { GithubLogo, GitBranch } from "@phosphor-icons/react";
export function SourceConnectorIcon({kind = "github_issues"}: {kind?: "github_issues" | "azure_devops"}) {
  if (kind === "azure_devops") return <GitBranch size={24} weight="fill" aria-hidden="true" focusable="false" />;
  return <GithubLogo size={24} weight="fill" aria-hidden="true" focusable="false" />;
}
