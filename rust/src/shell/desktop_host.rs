//! Event-driven lifetime of an owned desktop surface on an existing shell host.

use crate::{app_state::AppCommand, desktop_host_gate::HostTopology};

pub mod dcomp_diagnostic;

/// The platform adapter owns all native operations. It may inspect the shell
/// and create, verify, or release only its own surface.
pub trait DesktopHostAdapter {
    /// An ownership guard that also releases the surface on drop. It must
    /// track the owned instance, including if the shell destroys its window
    /// or the OS recycles its raw handle.
    type Surface;
    type Error;

    /// Independently check the current shell, ownership, relationships,
    /// geometry and below-icons ordering. Return `None` for missing, ambiguous
    /// or ineligible topology. This existing-only path cannot create WorkerW.
    fn discover_existing(&mut self) -> Result<Option<HostTopology>, Self::Error>;

    /// Verify that the same owned surface instance is still attached to the
    /// eligible topology in the expected layer, including its current layout.
    fn validate_owned(
        &mut self,
        surface: &Self::Surface,
        topology: HostTopology,
    ) -> Result<bool, Self::Error>;

    /// Revalidate the supplied topology at the point of use and verify the
    /// new surface before returning it. On failure, clean up any partial
    /// attachment before returning an error.
    fn attach_owned(&mut self, topology: HostTopology) -> Result<Self::Surface, Self::Error>;

    /// Release and confirm absence of the owned instance. An instance already
    /// destroyed by the shell counts as released. Keep the guard retryable on
    /// error and ensure dropping it after success cannot destroy a reused handle.
    fn release_owned(&mut self, surface: &mut Self::Surface) -> Result<(), Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum HostError<E> {
    Discovery(E),
    Validation(E),
    Attach(E),
    Release(E),
    Frame(E),
}

struct Attachment<S> {
    // Cleared before release so failed cleanup can never leave an active host.
    topology: Option<HostTopology>,
    surface: S,
}

/// A caller-driven shell component. The caller supplies the adapter and
/// schedules commands. Explicit Quit reports cleanup errors, and the
/// surface's ownership guard provides cleanup on drop.
pub struct DesktopHost<A: DesktopHostAdapter> {
    attachment: Option<Attachment<A::Surface>>,
    adapter: A,
    stopped: bool,
}

impl<A: DesktopHostAdapter> DesktopHost<A> {
    pub fn new(adapter: A) -> Self {
        Self {
            attachment: None,
            adapter,
            stopped: false,
        }
    }

    /// The last verified active topology. An invalidated surface awaiting
    /// cleanup is hidden from the caller.
    pub fn active_topology(&self) -> Option<HostTopology> {
        self.attachment.as_ref().and_then(|active| active.topology)
    }

    /// Use the current surface only after verifying the attached instance.
    /// Invalidation releases it without discovering or attaching a replacement.
    pub fn with_verified_surface<T>(
        &mut self,
        frame: impl FnOnce(&A::Surface) -> Result<T, A::Error>,
    ) -> Result<Option<T>, HostError<A::Error>> {
        let Some(active) = &self.attachment else {
            return Ok(None);
        };
        let Some(topology) = active.topology else {
            return Ok(None);
        };
        let result = match self.adapter.validate_owned(&active.surface, topology) {
            Ok(true) => frame(&active.surface).map(Some).map_err(HostError::Frame),
            Ok(false) => Ok(None),
            Err(error) => Err(HostError::Validation(error)),
        };
        if !matches!(result, Ok(Some(_))) {
            self.release()?;
        }
        result
    }

    /// Handle explicit shell events on the adapter's owning thread. If
    /// cleanup fails, that error takes precedence and blocks rediscovery until
    /// a subsequent event completes it. After Quit, only Quit can retry cleanup.
    pub fn handle_command(&mut self, command: AppCommand) -> Result<(), HostError<A::Error>> {
        use AppCommand::*;
        if command == Quit {
            self.stopped = true;
            return self.release();
        }
        if self.stopped {
            return Ok(());
        }

        match command {
            ShellRestart | DisplayChanged => self.release()?,
            Start | Tick => {
                if self.active_topology().is_none() {
                    self.release()?;
                }
            }
            _ => return Ok(()),
        }
        self.reconcile()
    }

    fn reconcile(&mut self) -> Result<(), HostError<A::Error>> {
        let mut topology = match self.discover() {
            Ok(Some(topology)) => topology,
            result => {
                self.release()?;
                return result.map(|_| ());
            }
        };
        if let Some(active) = &self.attachment {
            if active.topology == Some(topology) {
                match self.adapter.validate_owned(&active.surface, topology) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {}
                    Err(error) => {
                        self.release()?;
                        return Err(HostError::Validation(error));
                    }
                }
            }
            self.release()?;
            // Cleanup can overlap a shell change. Never attach using the
            // observation made while the old surface was still present.
            let Some(fresh) = self.discover()? else {
                return Ok(());
            };
            topology = fresh;
        }
        let surface = self
            .adapter
            .attach_owned(topology)
            .map_err(HostError::Attach)?;
        self.attachment = Some(Attachment {
            topology: Some(topology),
            surface,
        });
        Ok(())
    }

    fn discover(&mut self) -> Result<Option<HostTopology>, HostError<A::Error>> {
        self.adapter
            .discover_existing()
            .map_err(HostError::Discovery)
            .map(|result| {
                result.filter(|host| {
                    host.explorer_pid != 0
                        && ![host.shell, host.progman, host.defview, host.workerw].contains(&0)
                        && host.defview != host.shell
                        && host.defview != host.progman
                        && host.workerw != host.shell
                        && host.workerw != host.progman
                        && host.workerw != host.defview
                })
            })
    }

    fn release(&mut self) -> Result<(), HostError<A::Error>> {
        if let Some(active) = &mut self.attachment {
            active.topology = None;
            self.adapter
                .release_owned(&mut active.surface)
                .map_err(HostError::Release)?;
            self.attachment = None;
        }
        Ok(())
    }
}
