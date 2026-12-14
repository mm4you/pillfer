use std::cell::Cell;
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_SVG_ATTRIBUTE_POD_TYPE_FLOAT, ID2D1DeviceContext, ID2D1DeviceContext5, ID2D1SvgDocument,
    ID2D1SvgElement,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_core::{Interface, w};
use windows_numerics::Matrix3x2;

pub(super) const ICON_SIZE: f32 = 14.0;

pub(super) struct TabIcon {
    device: ID2D1DeviceContext5,
    document: ID2D1SvgDocument,
    root: ID2D1SvgElement,
    opacity: Cell<f32>,
}

impl TabIcon {
    pub(super) fn new(device: &ID2D1DeviceContext, svg: &[u8]) -> Option<Self> {
        let device: ID2D1DeviceContext5 = device.cast().ok()?;
        unsafe {
            let stream = SHCreateMemStream(Some(svg))?;
            let document = device
                .CreateSvgDocument(
                    &stream,
                    D2D_SIZE_F {
                        width: ICON_SIZE,
                        height: ICON_SIZE,
                    },
                )
                .ok()?;
            let root = document.GetRoot().ok()?;
            Some(Self {
                device,
                document,
                root,
                opacity: Cell::new(1.0),
            })
        }
    }

    pub(super) fn draw(&self, left: f32, top: f32, opacity: f32) -> bool {
        unsafe {
            if self.opacity.get() != opacity {
                if self
                    .root
                    .SetAttributeValue2(
                        w!("opacity"),
                        D2D1_SVG_ATTRIBUTE_POD_TYPE_FLOAT,
                        (&opacity as *const f32).cast(),
                        size_of::<f32>() as u32,
                    )
                    .is_err()
                {
                    return false;
                }
                self.opacity.set(opacity);
            }
            let mut transform = Matrix3x2::identity();
            self.device.GetTransform(&mut transform);
            self.device
                .SetTransform(&(Matrix3x2::translation(left, top) * transform));
            self.device.DrawSvgDocument(&self.document);
            self.device.SetTransform(&transform);
        }
        true
    }
}
