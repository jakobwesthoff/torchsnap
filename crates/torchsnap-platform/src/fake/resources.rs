// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use crate::Resources;

use super::Fake;

impl Resources for Fake {
    fn resource_dir(&self) -> Option<PathBuf> {
        self.state().resource_dir.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ResourceName;

    #[test]
    fn resolves_names_below_the_configured_directory() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(tmp.path().join("mascot/images")).expect("create dir");
        let fake = Fake::new();
        assert_eq!(fake.resolve(ResourceName::MascotImages), None);
        fake.state().resource_dir = Some(tmp.path().to_owned());
        assert_eq!(
            fake.resolve(ResourceName::MascotImages),
            Some(tmp.path().join("mascot/images"))
        );
        assert_eq!(fake.resolve(ResourceName::Gadgets), None);
    }
}
