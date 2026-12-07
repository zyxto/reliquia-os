//! Primitivas Linux de bajo nivel para `reliquia-session`: `pidfd_open`, `signalfd` y `poll`.
//!
//! Permiten supervisión completamente orientada a eventos (0.0% CPU en reposo)
//! y detección instantánea de caída de procesos hijos (< 1 ms hasta la reacción).

use std::io;
use std::mem;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

pub fn current_uid() -> u32 {
    // SAFETY: getuid siempre es seguro y no falla.
    unsafe { libc::getuid() }
}

/// Abre un descriptor `pidfd` para el PID indicado (Linux 5.3+).
pub fn pidfd_open(pid: u32) -> io::Result<OwnedFd> {
    // SAFETY: syscall SYS_pidfd_open con flags=0 (CLOEXEC por defecto en Linux).
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0 as libc::c_uint) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: fd válido y recién creado por el kernel.
        Ok(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
    }
}

pub fn send_signal(pid: u32, sig: i32) {
    if pid == 0 {
        return;
    }
    // SAFETY: kill sobre un PID positivo de un proceso hijo.
    unsafe {
        libc::kill(pid as libc::pid_t, sig);
    }
}

/// Captura `SIGTERM`, `SIGINT` y `SIGHUP` mediante `signalfd` para integrarlos en `poll()`.
pub struct SignalWatcher {
    fd: OwnedFd,
    prev_mask: libc::sigset_t,
}

impl SignalWatcher {
    pub fn new() -> io::Result<Self> {
        let mut mask: libc::sigset_t = unsafe { mem::zeroed() };
        let mut prev_mask: libc::sigset_t = unsafe { mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut mask);
            libc::sigaddset(&mut mask, libc::SIGTERM);
            libc::sigaddset(&mut mask, libc::SIGINT);
            libc::sigaddset(&mut mask, libc::SIGHUP);
            if libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut prev_mask) != 0 {
                return Err(io::Error::last_os_error());
            }
            let raw = libc::signalfd(-1, &mask, libc::SFD_NONBLOCK | libc::SFD_CLOEXEC);
            if raw < 0 {
                let err = io::Error::last_os_error();
                libc::pthread_sigmask(libc::SIG_SETMASK, &prev_mask, std::ptr::null_mut());
                return Err(err);
            }
            Ok(Self {
                fd: OwnedFd::from_raw_fd(raw),
                prev_mask,
            })
        }
    }

    pub fn raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// Lee las señales pendientes sin bloquear y devuelve el número de la primera recibida.
    pub fn drain_signal(&self) -> Option<i32> {
        let mut info: libc::signalfd_siginfo = unsafe { mem::zeroed() };
        let mut first = None;
        loop {
            let n = unsafe {
                libc::read(
                    self.fd.as_raw_fd(),
                    (&mut info as *mut libc::signalfd_siginfo).cast(),
                    mem::size_of::<libc::signalfd_siginfo>(),
                )
            };
            if n == mem::size_of::<libc::signalfd_siginfo>() as isize {
                if first.is_none() {
                    first = Some(info.ssi_signo as i32);
                }
            } else {
                break;
            }
        }
        first
    }
}

impl Drop for SignalWatcher {
    fn drop(&mut self) {
        unsafe {
            libc::pthread_sigmask(libc::SIG_SETMASK, &self.prev_mask, std::ptr::null_mut());
        }
    }
}

pub fn poll_fds(fds: &mut [libc::pollfd], timeout_ms: i32) -> io::Result<usize> {
    loop {
        // SAFETY: fds es un slice válido de pollfd durante toda la llamada.
        let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        return Ok(rc as usize);
    }
}
