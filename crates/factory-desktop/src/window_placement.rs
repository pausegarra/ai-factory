use gpui::{App, Bounds, Context, DisplayId, Pixels, Size, Window, point, px, size};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};
use uuid::Uuid;

pub fn minimum() -> Size<Pixels> {
    size(px(1000.), px(680.))
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Placement {
    width: u32,
    height: u32,
    // Older window-size.json files only contain the two content dimensions.
    position: Option<Position>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Position {
    x: f32,
    y: f32,
    display: Option<Uuid>,
    titlebar: f32,
}

impl Placement {
    fn capture(window: &Window, cx: &App) -> Option<Self> {
        let content = window.viewport_size();
        if window.is_fullscreen()
            || content.width < minimum().width
            || content.height < minimum().height
        {
            return None;
        }
        let display = window.display(cx)?;
        let frame = window.bounds();
        let offset = frame.origin - display.bounds().origin;
        Some(Self {
            width: content.width.as_f32().round() as u32,
            height: content.height.as_f32().round() as u32,
            position: Some(Position {
                x: offset.x.as_f32(),
                y: offset.y.as_f32(),
                display: display.uuid().ok(),
                titlebar: (frame.size.height - content.height).as_f32().max(0.),
            }),
        })
    }

    fn restore(
        &self,
        screen: Bounds<Pixels>,
        visible: Bounds<Pixels>,
        same_display: bool,
    ) -> Bounds<Pixels> {
        let titlebar = px(self.position.map_or(0., |p| p.titlebar));
        let content = size(
            px(self.width as f32)
                .min(visible.size.width)
                .max(minimum().width),
            px(self.height as f32)
                .min(visible.size.height - titlebar)
                .max(minimum().height),
        );
        // GPUI takes the top-left corner of the frame and the size of its content.
        let frame = size(content.width, content.height + titlebar);
        let requested = match self.position {
            Some(p) if same_display => screen.origin + point(px(p.x), px(p.y)),
            _ => Bounds::centered_at(visible.center(), frame).origin,
        };
        let left = visible.origin.x;
        let top = visible.origin.y;
        let origin = point(
            requested
                .x
                .clamp(left, (left + visible.size.width - frame.width).max(left)),
            requested
                .y
                .clamp(top, (top + visible.size.height - frame.height).max(top)),
        );
        Bounds::new(origin, content)
    }

    fn save(self, path: &Path) -> std::io::Result<()> {
        let temp = path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec(&self)?)?;
        fs::rename(temp, path)
    }
}

pub fn load(path: &Path, cx: &App) -> Option<(DisplayId, Bounds<Pixels>)> {
    let saved: Placement = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let id = saved.position.and_then(|p| p.display);
    let matched = id.and_then(|uuid| {
        cx.displays()
            .into_iter()
            .find(|display| display.uuid().ok() == Some(uuid))
    });
    let same_display = id.is_none() || matched.is_some();
    let display = matched.or_else(|| cx.primary_display())?;
    Some((
        display.id(),
        saved.restore(display.bounds(), display.visible_bounds(), same_display),
    ))
}

pub fn track<T: 'static>(path: PathBuf, window: &mut Window, cx: &mut Context<T>) {
    let latest = Rc::new(Cell::new(Placement::capture(window, cx)));
    let moved = latest.clone();
    cx.observe_window_bounds(window, move |_, window, cx| {
        if let Some(placement) = Placement::capture(window, cx) {
            moved.set(Some(placement));
        }
    })
    .detach();
    // Only touch disk once, before GPUI releases the window.
    cx.on_app_quit(move |_, _| {
        if let Some(placement) = latest.get()
            && let Err(error) = placement.save(&path)
        {
            eprintln!("Could not save window placement: {error}");
        }
        async {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.)))
    }
    fn visible() -> Bounds<Pixels> {
        Bounds::new(point(px(0.), px(30.)), size(px(1440.), px(840.)))
    }
    fn saved() -> Placement {
        Placement {
            width: 1100,
            height: 700,
            position: Some(Position {
                x: 73.,
                y: 92.,
                display: Some(Uuid::nil()),
                titlebar: 30.,
            }),
        }
    }
    #[test]
    fn legacy_size_only_files_still_load() {
        let saved: Placement = serde_json::from_str(r#"{"width":1100,"height":700}"#).unwrap();
        let bounds = saved.restore(screen(), visible(), true);
        assert_eq!(bounds.size, size(px(1100.), px(700.)));
        assert_eq!(bounds.center(), visible().center());
    }
    #[test]
    fn restore_position_or_center_when_monitor_disappears() {
        let saved = saved();
        assert_eq!(
            saved.restore(screen(), visible(), true).origin,
            point(px(73.), px(92.))
        );
        assert_eq!(
            saved.restore(screen(), visible(), false).origin,
            point(px(170.), px(85.))
        );
    }
    #[test]
    fn changed_work_area_keeps_title_bar_and_frame_accessible() {
        let mut saved = saved();
        saved.position.as_mut().unwrap().x = 1700.;
        saved.position.as_mut().unwrap().y = 850.;
        assert_eq!(
            saved.restore(screen(), visible(), true).origin,
            point(px(340.), px(140.))
        );
        saved.width = 1920;
        saved.height = 1080;
        let bounds = saved.restore(screen(), visible(), true);
        assert_eq!(bounds.origin, visible().origin);
        assert_eq!(bounds.size, size(px(1440.), px(810.)));
        let tiny = Bounds::new(point(px(0.), px(0.)), size(px(900.), px(600.)));
        assert_eq!(saved.restore(tiny, tiny, true).size, minimum());
    }
}
