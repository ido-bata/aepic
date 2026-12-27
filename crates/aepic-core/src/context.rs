//! `AeContext`: the thread-safe handle plugin code uses to reach AE.
//!
//! All AEGP suite calls funnel through the main-thread [`Dispatcher`];
//! `AeContext` is `Clone + Send + Sync` and safe to hold on any thread.
//! Time values use seconds (`f64`) and are converted to `A_Time` at the
//! boundary.

use crate::ae::Ae;
use crate::dispatch::DispatchHandle;
use crate::error::{AeError, Result};
use crate::model::Layer;
use crate::model::{Comp, Item, Project};

/// Handle for driving After Effects from any thread.
///
/// Cheap to clone. Methods block the calling thread until AE's main
/// thread completes the AEGP call; from the main thread itself they run
/// inline.
#[derive(Clone)]
pub struct AeContext {
    pub(crate) handle: DispatchHandle,
}

pub(crate) fn project_count(ae: &Ae) -> Result<i32> {
    let mut count = 0;
    let f = ae
        .proj()
        .AEGP_GetNumProjects
        .ok_or_else(|| AeError::local("AEGP_GetNumProjects missing"))?;
    unsafe { check(ae, "AEGP_GetNumProjects", f(&mut count))? };
    Ok(count)
}

pub(crate) fn recent_comp(ae: &Ae) -> Result<aepic_sys::AEGP_CompH> {
    let mut h = std::ptr::null_mut();
    let f = ae
        .comp()
        .AEGP_GetMostRecentlyUsedComp
        .ok_or_else(|| AeError::local("AEGP_GetMostRecentlyUsedComp missing"))?;
    unsafe { check(ae, "AEGP_GetMostRecentlyUsedComp", f(&mut h))? };
    Ok(h)
}

impl AeContext {
    pub(crate) fn new(handle: DispatchHandle) -> Self {
        AeContext { handle }
    }

    /// Escape hatch: run an arbitrary closure on the AE main thread with
    /// `&Ae`. Prefer the typed methods below; use this only for suite
    /// calls the safe API does not cover yet.
    pub fn call<R, F>(&self, f: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&Ae) -> Result<R> + Send + 'static,
    {
        self.handle.call(f)
    }

    /// All open projects, in AE's project order.
    pub fn projects(&self) -> Result<Vec<Project>> {
        self.call(|ae| {
            let count = project_count(ae)?;
            let mut out = Vec::with_capacity(count.max(0) as usize);
            for i in 0..count {
                let mut h = std::ptr::null_mut();
                let get = ae
                    .proj()
                    .AEGP_GetProjectByIndex
                    .ok_or_else(|| AeError::local("AEGP_GetProjectByIndex missing"))?;
                unsafe { check(ae, "AEGP_GetProjectByIndex", get(i, &mut h))? };
                if !h.is_null() {
                    let path = crate::model::project::project_path(ae, h).unwrap_or_default();
                    out.push(Project::new(ae, i, h, path)?);
                }
            }
            Ok(out)
        })
    }

    /// The first open project, or an error when none is open.
    pub fn project(&self) -> Result<Project> {
        self.projects()?
            .into_iter()
            .next()
            .ok_or_else(|| AeError::local("no project is open"))
    }

    /// The most recently used composition, or an error when there is none.
    /// Use [`Self::editing_target`] to also check AE's active item.
    pub fn active_comp(&self) -> Result<Comp> {
        self.call(|ae| {
            let h = recent_comp(ae)?;
            if h.is_null() {
                return Err(AeError::local("no active composition"));
            }
            let project = Project::foreground(ae)?;
            Comp::from_raw(ae, &project, h)
        })
    }

    /// Top-level items of `project` (comps, footage, folders).
    pub fn project_items(&self, project: Project) -> Result<Vec<Item>> {
        self.call(move |ae| project.items(ae))
    }

    /// Layers of `comp`, bottom to top (AE's layer order).
    pub fn layers(&self, comp: Comp) -> Result<Vec<Layer>> {
        self.call(move |ae| comp.layers(ae))
    }

    /// Create `name` as a new composition in `project`'s root folder.
    pub fn new_comp(
        &self,
        project: Project,
        name: &str,
        width: i32,
        height: i32,
        duration_secs: f64,
        fps: f64,
    ) -> Result<Comp> {
        let name = name.to_string();
        self.call(move |ae| {
            let root = project.root_folder();
            let root_h = root.resolve(ae)?;
            let name16 = crate::mem::Utf16Z::new(&name);
            let duration = crate::model::time::seconds_to_time(duration_secs);
            let rate = crate::model::time::ratio(fps);
            let aspect = crate::model::time::ratio(1.0);
            let mut comp_h = std::ptr::null_mut();
            let f = ae
                .comp()
                .AEGP_CreateComp
                .ok_or_else(|| AeError::local("AEGP_CreateComp missing"))?;
            unsafe {
                check(
                    ae,
                    "AEGP_CreateComp",
                    f(
                        root_h,
                        name16.as_ptr(),
                        width,
                        height,
                        &aspect,
                        &duration,
                        &rate,
                        &mut comp_h,
                    ),
                )?
            };
            if comp_h.is_null() {
                return Err(AeError::local("AEGP_CreateComp returned null"));
            }
            Comp::from_raw(ae, &project, comp_h)
        })
    }

    /// Create a new empty project.
    ///
    /// AEGP does expose `AEGP_NewProject` (ProjSuite6), but it takes no
    /// name and closes the current project without saving; this goes
    /// through the scripting engine (`app.newProject`) to preserve the
    /// `name` argument. Like the AEGP call, the current project is
    /// closed without saving.
    pub fn new_project(&self, name: &str) -> Result<()> {
        let script = format!(
            "app.newProject(\"{}\")",
            name.replace('\\', "\\\\").replace('"', "\\\"")
        );
        self.call(move |ae| {
            crate::script::execute_script(ae, &script)
                .map(|_| ())
                .map_err(|e| AeError::local(format!("newProject script failed: {e}")))
        })
    }

    /// Run `f` inside a named undo group; nested calls share the group.
    pub fn with_undo_group<R, F>(&self, name: &str, f: F) -> Result<R>
    where
        R: Send + 'static,
        F: FnOnce(&AeContext) -> Result<R> + Send + 'static,
    {
        let name = name.to_string();
        let handle = self.handle.clone();
        self.call(move |ae| {
            let group = crate::ae::UndoGroup::begin(ae, &name)?;
            let ctx = AeContext::new(handle);
            let result = f(&ctx);
            match result {
                Ok(v) => {
                    group.end()?;
                    Ok(v)
                }
                Err(e) => {
                    let _ = group.end();
                    Err(e)
                }
            }
        })
    }
}

impl std::fmt::Debug for AeContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AeContext").finish_non_exhaustive()
    }
}

pub(crate) unsafe fn check(_ae: &Ae, what: &str, err: i32) -> Result<()> {
    crate::error::check_aerr(what, err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn ae_context_is_send_sync() {
        assert_send_sync::<AeContext>();
    }
}
