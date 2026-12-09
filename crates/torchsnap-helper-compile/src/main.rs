// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `torchsnap-helper-compile`: the compile helper the app starts.

fn main() -> std::process::ExitCode {
    torchsnap_base::helper::serve::<torchsnap_helper_compile::Compile>(
        torchsnap_helper_compile::CompileServer::new(),
    )
}
