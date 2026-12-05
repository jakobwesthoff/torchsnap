// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use global_hotkey::hotkey::{Code, Modifiers};

#[test]
fn parses_the_hosts_accelerator_syntax() {
    let default = parse_accelerator("CmdOrCtrl+Shift+Space").expect("default parses");
    assert_eq!(
        default,
        HotKey::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space)
    );
    let setting = parse_accelerator("CommandOrControl+Space").expect("setting parses");
    assert_eq!(setting, HotKey::new(Some(Modifiers::SUPER), Code::Space));
    assert!(parse_accelerator("Nonsense+++").is_none());
}
