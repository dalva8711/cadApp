//! Hand-drawn 24x24 stroke icons (SF Symbols are not available to non-AppKit
//! renderers). They are tinted at draw time through `svg::Style::color`.
use iced::widget::svg;
use std::sync::OnceLock;

macro_rules! icon {
    ($name:ident, $body:expr) => {
        pub fn $name() -> svg::Handle {
            static H: OnceLock<svg::Handle> = OnceLock::new();
            H.get_or_init(|| {
                svg::Handle::from_memory(
                    format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
                        $body
                    )
                    .into_bytes(),
                )
            })
            .clone()
        }
    };
}

icon!(select, r#"<path d="M6 3.5l12.5 7.2-5.6 1.4-2.6 5.6z"/><path d="M13 12.3l4.2 6"/>"#);
icon!(sketch, r#"<path d="M4.5 19.5l1-4.2L16.3 4.5a2 2 0 0 1 2.8 0l.4.4a2 2 0 0 1 0 2.8L8.7 18.5z"/><path d="M14.5 6.3l3.2 3.2"/>"#);
icon!(line, r#"<path d="M6 18L18 6"/><circle cx="5" cy="19" r="1.6"/><circle cx="19" cy="5" r="1.6"/>"#);
icon!(rect, r#"<rect x="4" y="6.5" width="16" height="11" rx="1.8"/>"#);
icon!(circle, r#"<circle cx="12" cy="12" r="7.5"/><circle cx="12" cy="12" r="0.6" fill="black"/>"#);
icon!(extrude, r#"<path d="M4 15.5l8 4 8-4-8-4z"/><path d="M12 3v7"/><path d="M9 5.8L12 3l3 2.8"/>"#);
icon!(revolve, r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.5 4v4.5H15"/>"#);
icon!(fillet, r#"<path d="M5 20V12a7 7 0 0 1 7-7h7"/><path d="M5 5h3M5 5v3" opacity=".5"/>"#);
icon!(hole, r#"<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><circle cx="12" cy="12" r="4"/>"#);
icon!(measure, r#"<path d="M3.5 15.5L15.5 3.5l5 5-12 12z"/><path d="M7.5 11.5l2 2M10.5 8.5l2 2M13.5 5.5l2 2"/>"#);
icon!(search, r#"<circle cx="10.5" cy="10.5" r="6"/><path d="M15 15l5 5"/>"#);
icon!(sun, r#"<circle cx="12" cy="12" r="3.8"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>"#);
icon!(moon, r#"<path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z"/>"#);
icon!(auto, r#"<circle cx="12" cy="12" r="8"/><path d="M12 4a8 8 0 0 1 0 16z" fill="black"/>"#);
icon!(chevron_down, r#"<path d="M7 10l5 5 5-5"/>"#);
icon!(chevron_right, r#"<path d="M10 7l5 5-5 5"/>"#);
icon!(origin, r#"<path d="M5 19V6M5 19h13M5 19l9-9"/>"#);
icon!(plane, r#"<path d="M3 15l6-7h12l-6 7z"/>"#);
icon!(body, r#"<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"/><path d="M4 7.5l8 4.5 8-4.5M12 12v9"/>"#);
icon!(pocket, r#"<path d="M4 8.5l8 4 8-4-8-4z"/><path d="M12 21v-7"/><path d="M9 18.2l3 2.8 3-2.8"/>"#);
icon!(chamfer, r#"<path d="M5 20V10l5-5h9"/>"#);
icon!(mirror, r#"<path d="M12 3v18" stroke-dasharray="2 2.5"/><path d="M9 7L4 17h5zM15 7l5 10h-5z"/>"#);
icon!(sidebar, r#"<rect x="3" y="5" width="18" height="14" rx="2.5"/><path d="M9 5v14"/>"#);
icon!(share, r#"<path d="M12 15V3.5M8 7.5l4-4 4 4"/><path d="M6 11H5v9h14v-9h-1"/>"#);
icon!(check, r#"<circle cx="12" cy="12" r="8.5"/><path d="M8 12.3l2.7 2.7L16 9.5"/>"#);
