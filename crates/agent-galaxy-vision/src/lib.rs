//! Pure-Rust vision, OCR, hybrid AX+Vision fusion, Cobalt `#3A5CFF` Set-of-Mark,
//! coordinate transforms, and visual diff/guard primitives for `agent-galaxy`.

pub mod coordinates;
pub mod diff;
pub mod error;
pub mod guards;
pub mod ocr;
pub mod onnx_vision;
pub mod som;

pub use coordinates::{CoordinateSpace, ScreenDimensions};
pub use diff::{ObservationDiff, diff_elements, frame_diff_ratio};
pub use error::{VisionError, VisionResult};
pub use guards::visual_top_banner_hint;
pub use ocr::{
    BBox, OcrEngine, TesseractOcrEngine, UiElement, extract_tesseract_from_path,
    find_tesseract_bin, fuse_ax_and_vision, parse_tesseract_tsv, vision_capabilities,
};
pub use onnx_vision::{MODEL_DIR_ENV, detect_onnx_icons, resolve_model_dir, verify_model_sha256};
pub use som::{
    DEFAULT_INLINE_IMAGE_FORMAT, DEFAULT_INLINE_IMAGE_MAX_DIM, DEFAULT_INLINE_IMAGE_QUALITY,
    InlineImageBlock, RegionCrop, SOM_COBALT, draw_coordinate_grid, draw_som_markup,
    encode_inline_image, transform_png,
};
