//! A single inert XDG surface per client in private Sway and KWin tests.
//! A one-shot buffer needs no redraw loop or timing assumptions.
use std::{
    fs::File,
    os::fd::{AsFd, AsRawFd, FromRawFd},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_buffer, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_surface},
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

pub(super) const APP: &str = "org.halljoy.tests.surface";

struct Surface {
    root: wl_surface::WlSurface,
    pixels: wl_buffer::WlBuffer,
    mapped: bool,
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Surface {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Surface: ignore wl_compositor::WlCompositor);
delegate_noop!(Surface: ignore wl_surface::WlSurface);
delegate_noop!(Surface: ignore wl_shm::WlShm);
delegate_noop!(Surface: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Surface: ignore wl_buffer::WlBuffer);
delegate_noop!(Surface: ignore xdg_toplevel::XdgToplevel);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Surface {
    fn event(
        _: &mut Self,
        wm: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Surface {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            if !state.mapped {
                state.root.attach(Some(&state.pixels), 0, 0);
                state.root.damage(0, 0, 64, 64);
                state.root.commit();
                state.mapped = true;
            }
        }
    }
}

/// Dropping the connection releases exactly this client's objects.
pub(super) struct Client {
    queue: wayland_client::EventQueue<Surface>,
    surface: Surface,
}

impl Client {
    // This isolated client has one reader. Keep dispatching XDG pings
    // while the parent holds its stdin pipe, even after the initial frame.
    pub(super) fn until_closed(mut self) {
        let stdin = std::io::stdin();
        loop {
            self.queue.dispatch_pending(&mut self.surface).unwrap();
            self.queue.flush().unwrap();
            let mut fds = [
                libc::pollfd {
                    fd: self.queue.as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: stdin.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: both descriptors remain borrowed for the whole call.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) } < 0 {
                let err = std::io::Error::last_os_error();
                assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
                continue;
            }
            if fds[1].revents != 0 {
                return;
            }
            self.queue.blocking_dispatch(&mut self.surface).unwrap();
        }
    }
}

pub(super) fn spawn() -> Client {
    assert_eq!(std::env::var("HALLJOY_PRIVATE_WAYLAND").as_deref(), Ok("1"));
    let connection = Connection::connect_to_env().unwrap();
    let (globals, mut queue) = registry_queue_init::<Surface>(&connection).unwrap();
    let q = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&q, 1..=1, ()).unwrap();
    let shm: wl_shm::WlShm = globals.bind(&q, 1..=1, ()).unwrap();
    let wm: xdg_wm_base::XdgWmBase = globals.bind(&q, 1..=1, ()).unwrap();
    // SAFETY: this test is Linux-only. The name is NUL-terminated and the
    // fresh nonnegative descriptor transfers to exactly one File below.
    let fd = unsafe { libc::memfd_create(c"halljoy-fixture".as_ptr(), libc::MFD_CLOEXEC) };
    assert!(fd >= 0, "{}", std::io::Error::last_os_error());
    let file = unsafe { File::from_raw_fd(fd) };
    file.set_len(64 * 64 * 4).unwrap();
    let pool = shm.create_pool(file.as_fd(), 64 * 64 * 4, &q, ());
    let pixels = pool.create_buffer(0, 64, 64, 64 * 4, wl_shm::Format::Xrgb8888, &q, ());
    pool.destroy();
    let root = compositor.create_surface(&q, ());
    let xdg = wm.get_xdg_surface(&root, &q, ());
    let top = xdg.get_toplevel(&q, ());
    top.set_app_id(APP.to_owned());
    top.set_title("HallJoy focus fixture".to_owned());
    root.commit();
    let mut surface = Surface {
        root,
        pixels,
        mapped: false,
    };
    while !surface.mapped {
        queue.blocking_dispatch(&mut surface).unwrap();
    }
    queue.roundtrip(&mut surface).unwrap();
    Client { queue, surface }
}
