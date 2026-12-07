//! Coordinate space transforms across `pixel`, `point`/`dp`, `normalized` (`0..1`), and `hid` (`0..65535`).

use serde::{Deserialize, Serialize};

use crate::error::{VisionError, VisionResult};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoordinateSpace {
    #[default]
    Pixel,
    Point,
    Dp,
    Normalized,
    Hid,
}

impl CoordinateSpace {
    pub fn parse(raw: &str) -> VisionResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pixel" | "px" => Ok(Self::Pixel),
            "point" | "pt" => Ok(Self::Point),
            "dp" | "dip" => Ok(Self::Dp),
            "normalized" | "norm" => Ok(Self::Normalized),
            "hid" => Ok(Self::Hid),
            other => Err(VisionError::InvalidArgs(format!(
                "Unsupported coord_space '{other}' (expected pixel|point|dp|normalized|hid)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScreenDimensions {
    pub width: u32,
    pub height: u32,
    pub density_dpi: u32,
}

impl ScreenDimensions {
    pub fn new(width: u32, height: u32, density_dpi: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            density_dpi: density_dpi.max(1),
        }
    }

    pub fn scale(self) -> f64 {
        f64::from(self.density_dpi) / 160.0
    }

    /// Convert `(x, y)` in `space` into clamped physical display pixels.
    pub fn to_pixel(self, x: f64, y: f64, space: CoordinateSpace) -> VisionResult<(i32, i32)> {
        if !x.is_finite() || !y.is_finite() {
            return Err(VisionError::InvalidArgs(
                "Coordinates must be finite numbers.".into(),
            ));
        }
        let max_x = (self.width - 1) as i32;
        let max_y = (self.height - 1) as i32;
        let (px, py) = match space {
            CoordinateSpace::Pixel => (x.round() as i32, y.round() as i32),
            CoordinateSpace::Point | CoordinateSpace::Dp => {
                let s = self.scale();
                ((x * s).round() as i32, (y * s).round() as i32)
            }
            CoordinateSpace::Normalized => {
                if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                    return Err(VisionError::InvalidArgs(format!(
                        "Normalized coordinates must be within [0.0, 1.0], got ({x}, {y})."
                    )));
                }
                (
                    (x * f64::from(self.width)).round() as i32,
                    (y * f64::from(self.height)).round() as i32,
                )
            }
            CoordinateSpace::Hid => (
                ((x.clamp(0.0, 65535.0) / 65535.0) * f64::from(self.width)).round() as i32,
                ((y.clamp(0.0, 65535.0) / 65535.0) * f64::from(self.height)).round() as i32,
            ),
        };
        Ok((px.clamp(0, max_x), py.clamp(0, max_y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_all_coordinate_spaces() {
        let dims = ScreenDimensions::new(1080, 2400, 320); // scale = 2.0
        assert_eq!(
            dims.to_pixel(100.0, 200.0, CoordinateSpace::Pixel).unwrap(),
            (100, 200)
        );
        assert_eq!(
            dims.to_pixel(100.0, 200.0, CoordinateSpace::Dp).unwrap(),
            (200, 400)
        );
        assert_eq!(
            dims.to_pixel(100.0, 200.0, CoordinateSpace::Point).unwrap(),
            (200, 400)
        );
        assert_eq!(
            dims.to_pixel(0.5, 0.5, CoordinateSpace::Normalized)
                .unwrap(),
            (540, 1200)
        );
        assert_eq!(
            dims.to_pixel(32768.0, 32768.0, CoordinateSpace::Hid)
                .unwrap(),
            (540, 1200)
        );
    }
}
