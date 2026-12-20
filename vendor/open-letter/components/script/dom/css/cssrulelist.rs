// Copyright 2026 Open Letter, Inc.
// SPDX-License-Identifier: LicenseRef-OpenLetter-Tools-DAP

//! Open Letter additions to `components/script/dom/css/cssrulelist.rs`.
//!
//! Servo has no CSSOM interface yet for several rule kinds (`@position-try`,
//! `@container`, `@scope`, `@starting-style` and others), and building one panics
//! with `unimplemented!()`. Since the fork turns on container queries and anchor
//! positioning by default, pages that read `cssRules` meet these rules often. Here
//! such a rule is left out of the DOM: `cssRules[i]` gives `null` for it, the list's
//! length is unchanged, and the rule still applies to layout as usual.

#[allow(unused_imports)]
use super::*;
use style::stylesheets::CssRule as StyleCssRule;

/// Whether `CSSRule::new_specific` can build a DOM object for `rule` without
/// panicking. Keep in step with the match in `CSSRule::new_specific`.
pub(crate) fn has_dom_interface(rule: &StyleCssRule) -> bool {
    matches!(
        rule,
        StyleCssRule::Import(_) |
            StyleCssRule::Style(_) |
            StyleCssRule::FontFace(_) |
            StyleCssRule::FontFeatureValues(_) |
            StyleCssRule::Keyframes(_) |
            StyleCssRule::Media(_) |
            StyleCssRule::Namespace(_) |
            StyleCssRule::Supports(_) |
            StyleCssRule::LayerBlock(_) |
            StyleCssRule::LayerStatement(_) |
            StyleCssRule::Property(_) |
            StyleCssRule::NestedDeclarations(_)
    )
}

impl CSSRuleList {
    /// Whether the rule at `idx` gets a DOM object. Keyframe lists always do.
    pub(super) fn open_letter_item_has_dom_interface(&self, idx: u32) -> bool {
        match *self.rules.borrow() {
            RulesSource::Rules(ref rules) => {
                let guard = self.parent_stylesheet.shared_lock().read();
                rules
                    .read_with(&guard)
                    .0
                    .get(idx as usize)
                    .is_none_or(has_dom_interface)
            },
            RulesSource::Keyframes(_) => true,
        }
    }
}
