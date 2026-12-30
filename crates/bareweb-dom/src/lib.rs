pub mod css;
pub mod dom;
pub mod extract;
pub mod html;

pub use css::{
    apply_styles, apply_styles_for_viewport, apply_styles_subtree, apply_styles_with_compiled,
    compile_stylesheet, parse_color, AlignItems, AlignSelf, BoxSizing, Clear, Color,
    CompiledStylesheet, ComputedStyle, CssLen, Display, FlexBasis, FlexDirection, FlexWrap, Float,
    FontFaceRule, FontFamily, GridColumn, JustifyContent, Overflow, Position, TextAlign,
    TextTransform, TrackPiece, TrackRepeat, TrackSize, VerticalAlign,
};
pub use dom::{CanvasBuffer, Document, Node, NodeId, NodeKind, ShadowMode};
pub use extract::{
    build_form_submission, build_snapshot, encode_form_fields, format_agent_snapshot, resolve_url,
    set_input_value, url_encode, ElementRef, FormField, FormInfo, PageSnapshot,
};
pub use html::{decode_entities, parse_html, parse_html_fragment};
