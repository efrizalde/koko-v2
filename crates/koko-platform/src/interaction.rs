//! Host interaction split: gestures vs transfers.
//!
//! The Exact shell mixes two kinds of host interaction in
//! `app.contract`: pointer gestures (pan-to-resize) and data
//! transfers (file drop, clipboard paste/write, file picker).
//! Only transfers can force the Linux host onto its Rust query
//! worker path, which at the framework pin cannot be combined
//! with `rust.module` calls (see
//! `docs/linux-gesture-transfer.md`). Keeping the classification
//! here lets the contract owner route each action deliberately
//! instead of rediscovering which ones block the Linux plan.

/// Which side of the gesture/transfer split an interaction is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionClass {
    /// Pointer motion only; carries no payload across the host
    /// boundary and never needs the query worker.
    Gesture,
    /// Moves data (files, clipboard text) across the host
    /// boundary.
    Transfer,
}

/// A resizable shell region driven by a pan gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeTarget {
    /// Left navigation sidebar.
    Sidebar,
    /// Right dock panel.
    Dock,
}

impl ResizeTarget {
    /// Width bounds in px, matching the contract/data clamps
    /// (sidebar 208..=480, dock 416..=1600).
    pub fn width_bounds(self) -> (f64, f64) {
        match self {
            Self::Sidebar => (208.0, 480.0),
            Self::Dock => (416.0, 1600.0),
        }
    }

    /// New width after a pan of `dx` px from `width`. The dock
    /// handle sits on its left edge, so dragging right narrows
    /// it; the sidebar handle is on its right edge.
    pub fn panned_width(self, width: f64, dx: f64) -> f64 {
        let (min, max) = self.width_bounds();
        let next = match self {
            Self::Sidebar => width + dx,
            Self::Dock => width - dx,
        };
        if next.is_nan() {
            // An infinite pan against an infinite width (or a
            // NaN width) still has a direction: it runs into
            // the bound it drags toward, respecting the
            // dock's inverted handle.
            if dx.is_infinite() {
                let widening = (dx > 0.0) == matches!(self, Self::Sidebar);
                return if widening { max } else { min };
            }
            // A NaN gesture delta (or width) must not poison
            // the layout width; keep the current width, itself
            // clamped (a NaN width falls back to the minimum).
            return if width.is_nan() {
                min
            } else {
                width.clamp(min, max)
            };
        }
        next.clamp(min, max)
    }
}

/// One host interaction the shell declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostInteraction {
    /// `pan=` resize handle (sidebar / dock).
    PanResize(ResizeTarget),
    /// Composer `drop=` with a `DragEvent` payload.
    FileDrop,
    /// Composer `paste=` with a `ClipboardEvent` payload.
    ClipboardPaste,
    /// Clipboard write, either spelling: the host
    /// `copyText(...)` command or an `@exact/clipboard`
    /// `writeText` module send. Both count as a clipboard
    /// writer in the framework's Linux admission, so
    /// respelling the call does not unblock the plan
    /// (docs/linux-gesture-transfer.md).
    ClipboardWrite,
    /// Host `showOpenFilePicker(...)`.
    FilePicker,
}

impl HostInteraction {
    /// Gesture or transfer classification.
    pub fn class(self) -> InteractionClass {
        match self {
            Self::PanResize(_) => InteractionClass::Gesture,
            Self::FileDrop | Self::ClipboardPaste | Self::ClipboardWrite | Self::FilePicker => {
                InteractionClass::Transfer
            }
        }
    }

    /// Whether this interaction alone forces the Linux plan onto
    /// the Rust query worker at the framework pin. Only the
    /// clipboard writer does today (`clipboard_writer_required`
    /// in the framework's Linux op); drop/paste/picker payloads
    /// arrive as event arguments and do not.
    pub fn forces_linux_query_worker(self) -> bool {
        matches!(self, Self::ClipboardWrite)
    }
}

/// Inputs to the framework's Linux plan admission rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinuxPlanInputs {
    /// `rust.module.package` declared in `app.json`.
    pub rust_module_declared: bool,
    /// Plan needs a clipboard writer (any `copyText` call
    /// or `@exact/clipboard` `writeText` send).
    pub clipboard_writer_required: bool,
    /// Plan declares a `local/` module or view package.
    pub local_package_declared: bool,
}

/// Why `exact build linux --plan` refuses, if it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxPlanBlocker {
    /// "Linux module calls cannot be combined with a Rust query
    /// worker" — module declared while the plan needs the query
    /// worker (clipboard writer or `local/` package).
    ModuleWithQueryWorker,
}

/// Which module packages `app.json` declares, as named fields so
/// the two declarations cannot be swapped at the call site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModuleDeclarations {
    /// `rust.module.package` declared in `app.json`.
    pub rust_module: bool,
    /// Plan declares a `local/` module or view package.
    pub local_package: bool,
}

impl LinuxPlanInputs {
    /// Mirror of the pin's `cli/src/ops/linux.rs` admission
    /// rule, so the split can be tested without the framework.
    pub fn blocker(self) -> Option<LinuxPlanBlocker> {
        let needs_worker = self.clipboard_writer_required || self.local_package_declared;
        if needs_worker && self.rust_module_declared {
            Some(LinuxPlanBlocker::ModuleWithQueryWorker)
        } else {
            None
        }
    }

    /// Derive inputs from the interactions the shell declares.
    pub fn from_interactions(
        declared: ModuleDeclarations,
        interactions: &[HostInteraction],
    ) -> Self {
        Self {
            rust_module_declared: declared.rust_module,
            clipboard_writer_required: interactions.iter().any(|i| i.forces_linux_query_worker()),
            local_package_declared: declared.local_package,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL: &[HostInteraction] = &[
        HostInteraction::PanResize(ResizeTarget::Sidebar),
        HostInteraction::PanResize(ResizeTarget::Dock),
        HostInteraction::FileDrop,
        HostInteraction::ClipboardPaste,
        HostInteraction::ClipboardWrite,
        HostInteraction::FilePicker,
    ];

    #[test]
    fn pan_is_gesture_rest_are_transfers() {
        for interaction in SHELL {
            let expected = match interaction {
                HostInteraction::PanResize(_) => InteractionClass::Gesture,
                _ => InteractionClass::Transfer,
            };
            assert_eq!(interaction.class(), expected);
        }
    }

    #[test]
    fn only_clipboard_write_forces_query_worker() {
        for interaction in SHELL {
            assert_eq!(
                interaction.forces_linux_query_worker(),
                matches!(interaction, HostInteraction::ClipboardWrite),
            );
        }
    }

    #[test]
    fn current_shell_is_blocked_by_copy_text() {
        let inputs = LinuxPlanInputs::from_interactions(
            ModuleDeclarations {
                rust_module: true,
                local_package: false,
            },
            SHELL,
        );
        assert_eq!(
            inputs.blocker(),
            Some(LinuxPlanBlocker::ModuleWithQueryWorker)
        );
    }

    #[test]
    fn gestures_and_drop_alone_do_not_block() {
        let without_copy: Vec<_> = SHELL
            .iter()
            .copied()
            .filter(|i| !matches!(i, HostInteraction::ClipboardWrite))
            .collect();
        let inputs = LinuxPlanInputs::from_interactions(
            ModuleDeclarations {
                rust_module: true,
                local_package: false,
            },
            &without_copy,
        );
        assert_eq!(inputs.blocker(), None);
    }

    #[test]
    fn local_package_also_blocks_with_module() {
        let inputs = LinuxPlanInputs {
            rust_module_declared: true,
            clipboard_writer_required: false,
            local_package_declared: true,
        };
        assert_eq!(
            inputs.blocker(),
            Some(LinuxPlanBlocker::ModuleWithQueryWorker)
        );
    }

    #[test]
    fn no_module_no_blocker() {
        let inputs = LinuxPlanInputs::from_interactions(
            ModuleDeclarations {
                rust_module: false,
                local_package: false,
            },
            SHELL,
        );
        assert_eq!(inputs.blocker(), None);
    }

    #[test]
    fn sidebar_pan_clamps_to_contract_bounds() {
        let sidebar = ResizeTarget::Sidebar;
        assert_eq!(sidebar.panned_width(300.0, 40.0), 340.0);
        assert_eq!(sidebar.panned_width(300.0, -400.0), 208.0);
        assert_eq!(sidebar.panned_width(300.0, 400.0), 480.0);
    }

    #[test]
    fn dock_pan_is_inverted_and_clamped() {
        let dock = ResizeTarget::Dock;
        assert_eq!(dock.width_bounds(), (416.0, 1600.0));
        assert_eq!(dock.panned_width(600.0, 40.0), 560.0);
        assert_eq!(dock.panned_width(600.0, -2000.0), 1600.0);
        assert_eq!(dock.panned_width(600.0, 400.0), 416.0);
    }

    #[test]
    fn pan_nan_and_infinite_deltas_do_not_poison_width() {
        let sidebar = ResizeTarget::Sidebar;
        // NaN delta keeps the current (clamped) width.
        assert_eq!(sidebar.panned_width(300.0, f64::NAN), 300.0);
        assert_eq!(sidebar.panned_width(100.0, f64::NAN), 208.0);
        // NaN width falls back to the minimum bound.
        assert_eq!(sidebar.panned_width(f64::NAN, 10.0), 208.0);
        assert_eq!(ResizeTarget::Dock.panned_width(f64::NAN, f64::NAN), 416.0);
        // Infinite deltas clamp to the bound they run into,
        // respecting the dock's inverted handle.
        assert_eq!(sidebar.panned_width(300.0, f64::INFINITY), 480.0);
        assert_eq!(sidebar.panned_width(300.0, f64::NEG_INFINITY), 208.0);
        assert_eq!(ResizeTarget::Dock.panned_width(600.0, f64::INFINITY), 416.0);
        assert_eq!(
            ResizeTarget::Dock.panned_width(600.0, f64::NEG_INFINITY),
            1600.0
        );
    }

    #[test]
    fn empty_shell_and_local_package_without_module_do_not_block() {
        let empty = LinuxPlanInputs::from_interactions(
            ModuleDeclarations {
                rust_module: true,
                local_package: false,
            },
            &[],
        );
        assert!(!empty.clipboard_writer_required);
        assert_eq!(empty.blocker(), None);
        // A local package needs the worker, but without a Rust
        // module there is nothing to conflict with.
        let local_only = LinuxPlanInputs::from_interactions(
            ModuleDeclarations {
                rust_module: false,
                local_package: true,
            },
            SHELL,
        );
        assert!(local_only.clipboard_writer_required);
        assert_eq!(local_only.blocker(), None);
    }

    #[test]
    fn pan_at_exact_bounds_is_identity() {
        for target in [ResizeTarget::Sidebar, ResizeTarget::Dock] {
            let (min, max) = target.width_bounds();
            assert_eq!(target.panned_width(min, 0.0), min);
            assert_eq!(target.panned_width(max, 0.0), max);
            // Out-of-range starting widths clamp even with no pan.
            assert_eq!(target.panned_width(min - 50.0, 0.0), min);
            assert_eq!(target.panned_width(max + 50.0, 0.0), max);
        }
    }

    #[test]
    fn pan_infinite_width_clamps_to_bounds() {
        // A corrupt persisted width must not stick at infinity:
        // any finite pan lands inside the contract bounds.
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(f64::INFINITY, 0.0),
            480.0
        );
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(f64::NEG_INFINITY, 10.0),
            208.0
        );
        assert_eq!(ResizeTarget::Dock.panned_width(f64::INFINITY, 0.0), 1600.0);
        assert_eq!(
            ResizeTarget::Dock.panned_width(f64::NEG_INFINITY, -10.0),
            416.0
        );
    }

    #[test]
    fn resize_bounds_are_ordered_and_positive() {
        for target in [ResizeTarget::Sidebar, ResizeTarget::Dock] {
            let (min, max) = target.width_bounds();
            assert!(min > 0.0 && min < max, "{target:?}");
            // Panning from either bound by zero is identity.
            assert_eq!(target.panned_width(min, 0.0), min);
            assert_eq!(target.panned_width(max, 0.0), max);
        }
    }

    #[test]
    fn linux_plan_blocker_truth_table() {
        // Blocked exactly when a Rust module is declared and
        // something (clipboard writer or local package) needs
        // the query worker; every other combination admits.
        for module in [false, true] {
            for clipboard in [false, true] {
                for local in [false, true] {
                    let inputs = LinuxPlanInputs {
                        rust_module_declared: module,
                        clipboard_writer_required: clipboard,
                        local_package_declared: local,
                    };
                    let expected = (module && (clipboard || local))
                        .then_some(LinuxPlanBlocker::ModuleWithQueryWorker);
                    assert_eq!(
                        inputs.blocker(),
                        expected,
                        "module={module} clipboard={clipboard} local={local}"
                    );
                }
            }
        }
        // Deriving from interactions: duplicate clipboard
        // writers still just require the worker once, and a
        // shell with only transfers other than clipboard
        // write admits with a module.
        let inputs = LinuxPlanInputs::from_interactions(
            ModuleDeclarations {
                rust_module: true,
                local_package: false,
            },
            &[
                HostInteraction::ClipboardWrite,
                HostInteraction::ClipboardWrite,
            ],
        );
        assert!(inputs.clipboard_writer_required);
        assert_eq!(
            inputs.blocker(),
            Some(LinuxPlanBlocker::ModuleWithQueryWorker)
        );
    }

    #[test]
    fn panned_width_infinite_and_out_of_bounds_inputs_clamp() {
        // Infinite deltas/widths clamp to the bounds, never
        // poison the layout.
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(300.0, f64::INFINITY),
            480.0
        );
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(300.0, f64::NEG_INFINITY),
            208.0
        );
        assert_eq!(ResizeTarget::Dock.panned_width(800.0, f64::INFINITY), 416.0);
        assert_eq!(
            ResizeTarget::Dock.panned_width(800.0, f64::NEG_INFINITY),
            1600.0
        );
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(f64::INFINITY, 0.0),
            480.0
        );
        // A zero pan re-clamps a stale out-of-bounds width.
        assert_eq!(ResizeTarget::Dock.panned_width(100.0, 0.0), 416.0);
        assert_eq!(ResizeTarget::Sidebar.panned_width(999.0, 0.0), 480.0);
    }

    #[test]
    fn panned_width_infinite_against_infinite_keeps_direction() {
        // inf - inf is NaN, but the drag direction is not:
        // an infinite pan runs into the bound it drags
        // toward instead of sticking at the corrupt width's
        // clamp (dock dragging right narrows to the minimum).
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(f64::INFINITY, f64::NEG_INFINITY),
            208.0
        );
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(f64::NEG_INFINITY, f64::INFINITY),
            480.0
        );
        assert_eq!(
            ResizeTarget::Dock.panned_width(f64::INFINITY, f64::INFINITY),
            416.0
        );
        assert_eq!(
            ResizeTarget::Dock.panned_width(f64::NEG_INFINITY, f64::NEG_INFINITY),
            1600.0
        );
        // A NaN width with an infinite pan likewise follows
        // the pan, not the minimum fallback.
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(f64::NAN, f64::INFINITY),
            480.0
        );
        assert_eq!(
            ResizeTarget::Dock.panned_width(f64::NAN, f64::INFINITY),
            416.0
        );
    }

    #[test]
    fn panned_width_negative_zero_and_subnormal_inputs() {
        // Signed zero and subnormal widths/deltas are just
        // tiny numbers: they clamp like any out-of-bounds
        // width and never produce a negative or NaN layout.
        assert_eq!(ResizeTarget::Sidebar.panned_width(-0.0, -0.0), 208.0);
        assert_eq!(ResizeTarget::Dock.panned_width(-0.0, 0.0), 416.0);
        assert_eq!(
            ResizeTarget::Sidebar.panned_width(300.0, f64::MIN_POSITIVE),
            300.0
        );
        assert_eq!(
            ResizeTarget::Dock.panned_width(600.0, -f64::MIN_POSITIVE),
            600.0
        );
        for target in [ResizeTarget::Sidebar, ResizeTarget::Dock] {
            let (min, max) = target.width_bounds();
            let width = target.panned_width(f64::MIN_POSITIVE, f64::MIN_POSITIVE);
            assert!((min..=max).contains(&width), "{target:?} {width}");
        }
    }
}
