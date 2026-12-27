use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::System::DispatcherQueue;
use windows::UI::Composition::{Compositor, ContainerVisual};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::{Error, IInspectable, Interface, Result};
use windows_numerics::Vector2;

use crate::webview::Snapshot;

struct Graphics {
    compositor: Compositor,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    surfaces: IDirect3DDevice,
}

thread_local! {
    static GRAPHICS: RefCell<Option<Rc<Graphics>>> = const { RefCell::new(None) };
}

fn graphics() -> Result<Rc<Graphics>> {
    if let Some(graphics) = GRAPHICS.with_borrow(Clone::clone)
        && unsafe { graphics.device.GetDeviceRemovedReason() }.is_ok()
    {
        return Ok(graphics);
    }
    if DispatcherQueue::GetForCurrentThread().is_err() {
        let options = DispatcherQueueOptions {
            dwSize: u32::try_from(size_of::<DispatcherQueueOptions>()).unwrap_or(0),
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        std::mem::forget(unsafe { CreateDispatcherQueueController(options) }?);
    }
    let (mut device, mut context) = (None, None);
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let created = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                Some(&raw mut context),
            )
        };
        if created.is_ok() {
            break;
        }
    }
    let (device, context) = device.zip(context).ok_or_else(Error::from_thread)?;
    let surfaces =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?) }?.cast()?;
    let graphics = Rc::new(Graphics {
        compositor: Compositor::new()?,
        device,
        context,
        surfaces,
    });
    GRAPHICS.set(Some(graphics.clone()));
    Ok(graphics)
}

struct Frame {
    texture: ID3D11Texture2D,
    width: u32,
    height: u32,
}

pub(super) struct Capture {
    graphics: Rc<Graphics>,
    pub(super) visual: ContainerVisual,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: Cell<SizeInt32>,
    latest: RefCell<Option<Frame>>,
}

impl Capture {
    pub(super) fn new(
        width: i32,
        height: i32,
        arrived: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let graphics = graphics()?;
        let visual = graphics.compositor.CreateContainerVisual()?;
        let size = SizeInt32 {
            Width: width,
            Height: height,
        };
        resize(&visual, size)?;
        visual.SetIsVisible(true)?;
        let item = GraphicsCaptureItem::CreateFromVisual(&visual)?;
        let pool = Direct3D11CaptureFramePool::Create(
            &graphics.surfaces,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        pool.FrameArrived(
            &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
                arrived();
                Ok(())
            }),
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Self {
            graphics,
            visual,
            pool,
            session,
            size: Cell::new(size),
            latest: RefCell::default(),
        })
    }

    pub(super) fn resize(&self, width: i32, height: i32) -> Result<()> {
        let size = SizeInt32 {
            Width: width,
            Height: height,
        };
        if self.size.replace(size) == size {
            return Ok(());
        }
        resize(&self.visual, size)?;
        self.pool.Recreate(
            &self.graphics.surfaces,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )
    }

    pub(super) fn receive(&self) -> bool {
        let mut received = false;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            received |= self.keep(&frame.Surface()).is_ok();
            let _ = frame.Close();
        }
        received
    }

    fn keep(
        &self,
        surface: &Result<windows::Graphics::DirectX::Direct3D11::IDirect3DSurface>,
    ) -> Result<()> {
        let surface = surface.as_ref().map_err(Clone::clone)?;
        let source: ID3D11Texture2D = unsafe {
            surface
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()
        }?;
        let mut description = D3D11_TEXTURE2D_DESC::default();
        unsafe { source.GetDesc(&raw mut description) };
        let mut latest = self.latest.borrow_mut();
        if latest.as_ref().is_none_or(|frame| {
            (frame.width, frame.height) != (description.Width, description.Height)
        }) {
            description.Usage = D3D11_USAGE_STAGING;
            description.BindFlags = 0;
            description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0.cast_unsigned();
            description.MiscFlags = 0;
            let mut texture = None;
            unsafe {
                self.graphics.device.CreateTexture2D(
                    &raw const description,
                    None,
                    Some(&raw mut texture),
                )
            }?;
            *latest = texture.map(|texture| Frame {
                texture,
                width: description.Width,
                height: description.Height,
            });
        }
        if let Some(frame) = latest.as_ref() {
            unsafe {
                self.graphics.context.CopyResource(&frame.texture, &source);
            }
        }
        Ok(())
    }

    pub(super) fn read(&self) -> Option<Snapshot> {
        let latest = self.latest.borrow();
        let frame = latest.as_ref()?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.graphics
                .context
                .Map(&frame.texture, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
        }
        .ok()?;
        let row = frame.width as usize * 4;
        let mut bgra = Vec::with_capacity(row * frame.height as usize);
        for line in 0..frame.height as usize {
            bgra.extend_from_slice(unsafe {
                std::slice::from_raw_parts(
                    mapped
                        .pData
                        .cast::<u8>()
                        .add(line * mapped.RowPitch as usize),
                    row,
                )
            });
        }
        unsafe { self.graphics.context.Unmap(&frame.texture, 0) };
        Some(Snapshot {
            width: frame.width,
            height: frame.height,
            bgra,
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Page sizes are a few thousand pixels"
)]
fn resize(visual: &ContainerVisual, size: SizeInt32) -> Result<()> {
    visual.SetSize(Vector2 {
        X: size.Width as f32,
        Y: size.Height as f32,
    })
}
