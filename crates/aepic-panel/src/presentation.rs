//! Frame-presentation decision state, separated from the AppKit commit.
//!
//! `panel_view` owns the platform side — turning [`FrameImage`] pixels
//! into a `CGImage`, writing `CALayer.contents`/`backgroundColor` and
//! reporting whether that commit ran. This module owns the *decision*
//! side so the retry and input-gate rules are testable without a window:
//!
//! - which pixels and background one frame outcome resolves to,
//! - whether a stashed frame may be reused (only while its recorded
//!   background still matches),
//! - when input is blocked: clicks computed against the old frame must
//!   not act on geometry the new frame has not presented yet,
//! - when a failed commit is retried versus dropped.
//!
//! The invariants under test (issue #91, case C19): after a failed
//! commit, input stays blocked until a *new* image and the current
//! background have been committed together; a geometry change drops the
//! stashed pixels but keeps the owed state; a backend without theme
//! backgrounds (legacy mode) has no pair to desync, so failures there
//! are not retried.

use crate::cpui_host::FrameImage;

/// sRGB triple committed beneath the transparent frame pixels.
pub type Background = (f64, f64, f64);

/// What one frame outcome resolved to, produced by
/// [`Presentation::select`] and consumed by [`Presentation::settle`].
pub struct FramePlan {
    /// Pixels to commit; `None` leaves `layer.contents` untouched.
    pub image: Option<FrameImage>,
    /// The frame's composition background, when the backend provides
    /// one. `None` selects legacy mode: no pair is kept in sync.
    pub background: Option<Background>,
    /// Background to commit — `Some` only when it differs from the last
    /// successfully presented one.
    pub changed_background: Option<Background>,
    /// A previously owed image+background pair is still unsettled, so a
    /// commit without pixels must fail rather than desync them.
    pub require_image: bool,
}

/// Last-presented background, the image+background pair still owed after
/// a failed commit, and the input gate derived from them.
#[derive(Default)]
pub struct Presentation {
    presented_background: Option<Background>,
    awaiting_image: bool,
    pending_image: Option<(FrameImage, Background)>,
}

impl Presentation {
    /// Input may reach the backend only when no presented pair is owed;
    /// a click aimed at the old frame's rect must not land on the new
    /// one before it is on screen.
    pub fn accepts_input(&self) -> bool {
        !self.awaiting_image
    }

    /// A geometry change drops the stashed frame: its pixels were
    /// rendered for the old size. `awaiting_image` survives — the resize
    /// itself produces the fresh frame that settles the pair.
    pub fn note_geometry_change(&mut self) {
        self.pending_image = None;
    }

    /// Resolve one frame outcome to the pixels/background the platform
    /// should commit, consuming any stashed retry frame whose recorded
    /// background still matches the current one.
    pub fn select(
        &mut self,
        image: Option<FrameImage>,
        background: Option<Background>,
    ) -> FramePlan {
        let pending = self.pending_image.take();
        let Some(background) = background else {
            // Legacy mode has no composition background to keep in sync;
            // a missing image cannot desync a pair, so input is free.
            self.awaiting_image = false;
            return FramePlan {
                image,
                background: None,
                changed_background: None,
                require_image: false,
            };
        };
        let image = image.or_else(|| {
            pending
                .filter(|(_, previous)| *previous == background)
                .map(|(image, _)| image)
        });
        FramePlan {
            image,
            background: Some(background),
            changed_background: (self.presented_background != Some(background))
                .then_some(background),
            require_image: self.awaiting_image,
        }
    }

    /// Record the platform commit outcome. Returns `true` when the
    /// caller must run the retry path: re-ask the backend for an image,
    /// keep input blocked and repaint on a short wake. `false` means the
    /// frame is done — presented, or unrecoverable without a background.
    pub fn settle(&mut self, plan: FramePlan, committed: bool) -> bool {
        if committed {
            // Pixels were committed: the owed pair is settled. A
            // background-only commit leaves `awaiting_image` untouched —
            // it can only be set while an image is owed anyway.
            if plan.image.is_some() {
                self.awaiting_image = false;
            }
            if let Some(background) = plan.changed_background {
                self.presented_background = Some(background);
            }
            return false;
        }
        // Without a composition background there is no pair to keep in
        // sync; the legacy path treats the frame as done.
        let Some(background) = plan.background else {
            return false;
        };
        // Keep the pixels with their background for a platform-only
        // retry; a missing image leaves the owed state as it was.
        if let Some(image) = plan.image {
            self.awaiting_image = true;
            self.pending_image = Some((image, background));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG_DARK: Background = (0.1, 0.1, 0.12);
    const BG_LIGHT: Background = (0.9, 0.9, 0.9);

    fn image(marker: u32) -> FrameImage {
        FrameImage {
            width: 2,
            height: 2,
            pixels: vec![marker; 4],
        }
    }

    fn marker(plan: &FramePlan) -> Option<u32> {
        plan.image.as_ref().map(|image| image.pixels[0])
    }

    /// One full present cycle: select → platform commit → settle.
    fn present(
        p: &mut Presentation,
        image: Option<FrameImage>,
        bg: Option<Background>,
        ok: bool,
    ) -> bool {
        let plan = p.select(image, bg);
        p.settle(plan, ok)
    }

    #[test]
    fn first_present_commits_image_and_background_and_accepts_input() {
        let mut p = Presentation::default();
        assert!(p.accepts_input());
        let plan = p.select(Some(image(0xFF112233)), Some(BG_DARK));
        assert_eq!(plan.changed_background, Some(BG_DARK));
        assert!(!plan.require_image);
        assert!(!p.settle(plan, true));
        assert!(p.accepts_input());
        // Same background again: nothing left to commit.
        let plan = p.select(None, Some(BG_DARK));
        assert!(plan.image.is_none());
        assert_eq!(plan.changed_background, None);
    }

    #[test]
    fn failed_commit_blocks_input_until_image_and_background_commit_together() {
        let mut p = Presentation::default();
        present(&mut p, Some(image(1)), Some(BG_DARK), true);

        // Theme flips and the image transform fails: the new pair is owed.
        assert!(present(&mut p, Some(image(2)), Some(BG_LIGHT), false));
        assert!(!p.accepts_input(), "old-rect clicks must not pass");

        // A frame without new pixels reuses the stashed image only while
        // the background still matches.
        let plan = p.select(None, Some(BG_LIGHT));
        assert_eq!(marker(&plan), Some(2));
        assert_eq!(plan.changed_background, Some(BG_LIGHT));
        assert!(plan.require_image);
        assert!(!p.settle(plan, true));
        assert!(
            p.accepts_input(),
            "input returns once the pair is on screen"
        );

        // The reused background is now presented: a bare frame is a no-op.
        let plan = p.select(None, Some(BG_LIGHT));
        assert!(plan.image.is_none() && plan.changed_background.is_none());
    }

    #[test]
    fn background_change_while_awaiting_drops_stale_pixels() {
        let mut p = Presentation::default();
        present(&mut p, Some(image(1)), Some(BG_DARK), true);
        present(&mut p, Some(image(2)), Some(BG_LIGHT), false);
        assert!(!p.accepts_input());

        // The theme moved again before the retry: the stashed image was
        // rendered for the old background and must not be committed.
        let plan = p.select(None, Some(BG_DARK));
        assert!(plan.image.is_none(), "stale pixels are not reused");
        assert!(plan.require_image);
        assert!(p.settle(plan, false), "still owed → retry");
        assert!(!p.accepts_input());

        // The backend's next frame carries fresh pixels for the new
        // background; committing them settles everything at once.
        let plan = p.select(Some(image(3)), Some(BG_DARK));
        assert_eq!(marker(&plan), Some(3));
        assert!(!p.settle(plan, true));
        assert!(p.accepts_input());
    }

    #[test]
    fn geometry_change_drops_stashed_pixels_but_keeps_the_owed_state() {
        let mut p = Presentation::default();
        present(&mut p, Some(image(1)), Some(BG_DARK), true);
        present(&mut p, Some(image(2)), Some(BG_LIGHT), false);
        assert!(!p.accepts_input());

        p.note_geometry_change();
        assert!(!p.accepts_input(), "resize does not unblock input");

        // The pending frame is gone: a bare outcome can no longer supply
        // pixels, so the commit still fails and the retry continues.
        let plan = p.select(None, Some(BG_LIGHT));
        assert!(plan.image.is_none());
        assert!(p.settle(plan, false));
        assert!(!p.accepts_input());

        // The resize-produced frame arrives with correctly sized pixels.
        let plan = p.select(Some(image(4)), Some(BG_LIGHT));
        assert!(!p.settle(plan, true));
        assert!(p.accepts_input());
    }

    #[test]
    fn missing_image_while_awaiting_fails_even_when_nothing_else_changed() {
        let mut p = Presentation::default();
        present(&mut p, Some(image(1)), Some(BG_DARK), true);
        present(&mut p, Some(image(2)), Some(BG_LIGHT), false);
        // The theme returns to the presented background before the retry:
        // the stashed pixels were rendered for BG_LIGHT and are dropped,
        // leaving the owed state with no pixels and nothing else to
        // commit — the commit must still fail rather than report success.
        let plan = p.select(None, Some(BG_DARK));
        assert!(plan.image.is_none());
        assert!(plan.require_image);
        assert!(p.settle(plan, false));
        assert!(!p.accepts_input());
        let plan = p.select(None, Some(BG_DARK));
        assert!(plan.image.is_none() && plan.changed_background.is_none());
        assert!(plan.require_image);
        assert!(p.settle(plan, false));
        assert!(!p.accepts_input());
        // Fresh pixels for the current background settle the pair.
        let plan = p.select(Some(image(3)), Some(BG_DARK));
        assert!(!p.settle(plan, true));
        assert!(p.accepts_input());
    }

    #[test]
    fn legacy_mode_without_background_never_retries_or_blocks() {
        let mut p = Presentation::default();
        // No theme background: image commits and failures are terminal.
        assert!(!present(&mut p, Some(image(1)), None, false));
        assert!(p.accepts_input());
        assert!(!present(&mut p, Some(image(2)), None, true));
        assert!(p.accepts_input());
        // Even a previously owed pair is released when the backend stops
        // reporting a background.
        let mut p = Presentation::default();
        present(&mut p, Some(image(1)), Some(BG_DARK), true);
        present(&mut p, Some(image(2)), Some(BG_LIGHT), false);
        assert!(!p.accepts_input());
        assert!(!present(&mut p, None, None, true));
        assert!(p.accepts_input());
    }

    #[test]
    fn failed_commit_restashes_the_newest_pixels() {
        let mut p = Presentation::default();
        present(&mut p, Some(image(1)), Some(BG_DARK), true);
        present(&mut p, Some(image(2)), Some(BG_LIGHT), false);
        // A frame whose image transform fails but whose background
        // matches the pending one still cannot settle: pixels are owed.
        let plan = p.select(Some(image(3)), Some(BG_LIGHT));
        // Simulate transform failure: settle(false) re-stashes image 3.
        assert!(p.settle(plan, false));
        assert!(!p.accepts_input());
        // Now commit the stashed image with an unchanged background:
        // presented_background was never updated by the failures.
        let plan = p.select(None, Some(BG_LIGHT));
        assert_eq!(marker(&plan), Some(3));
        assert_eq!(plan.changed_background, Some(BG_LIGHT));
        assert!(!p.settle(plan, true));
        assert!(p.accepts_input());
        // And the background really was committed this time.
        let plan = p.select(None, Some(BG_LIGHT));
        assert!(plan.changed_background.is_none());
    }
}
