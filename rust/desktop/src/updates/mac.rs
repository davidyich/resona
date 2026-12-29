//! Both versions must use the same signing identity and channel. Stable
//! supports Resona's pinned releases and notarized Developer ID releases.
//! Test has its own bundle identifier and only accepts the pinned signer.
use semver::Version;

#[cfg(any(test, not(feature = "test-channel")))]
const ID: &str = "run.devos.resona";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    team: String,
    requirement: String,
    version: Version,
}

#[cfg(any(test, not(feature = "test-channel")))]
fn signed_identity(
    signature: &str,
    bundle_id: &str,
    version: &str,
    assessment: &str,
) -> Option<Identity> {
    let unique = |prefix: &str| {
        let mut lines = signature
            .lines()
            .filter_map(|line| line.strip_prefix(prefix));
        let item = lines.next()?;
        lines.next().is_none().then_some(item)
    };
    let team = unique("TeamIdentifier=")?;
    let mut requirements = signature.lines().filter_map(|line| {
        line.strip_prefix("# ")
            .unwrap_or(line)
            .strip_prefix("designated => ")
    });
    let requirement = requirements.next()?;
    let parsed = stable_version(version)?;
    if bundle_id != ID
        || unique("Identifier=")? != ID
        || team.len() != 10
        || !team
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        || requirement.trim().is_empty()
        || requirements.next().is_some()
        || !signature
            .lines()
            .any(|line| line.starts_with("Authority=Developer ID Application: "))
        || !signature
            .lines()
            .any(|line| line == "Authority=Apple Root CA")
        || assessment
            .lines()
            .filter(|line| line.starts_with("source="))
            .ne(["source=Notarized Developer ID"])
    {
        return None;
    }
    Some(Identity {
        team: team.into(),
        requirement: requirement.into(),
        version: parsed,
    })
}

fn same_upgrade(old: &Identity, next: &Identity, target: &Version, installed: &str) -> bool {
    old.team == next.team
        && old.version.to_string() == installed
        && next.version == *target
        && next.version > old.version
}

// Recheck names and application identities after the atomic exchange. Keep
// the previous application if Launch Services refuses the new one.
fn replace_and_reopen<E>(
    mut exchange: impl FnMut() -> Result<(), E>,
    mut open: impl FnMut(bool) -> Result<(), E>,
) -> Result<(), E> {
    if let Err(failure) = exchange() {
        // The atomic swap leaves the previous bundle untouched on failure.
        open(false)?;
        return Err(failure);
    }
    if let Err(failure) = open(true) {
        exchange()?;
        open(false)?;
        return Err(failure);
    }
    Ok(())
}

#[cfg(all(
    target_os = "macos",
    any(feature = "installed", feature = "test-channel")
))]
#[cfg_attr(test, allow(dead_code))]
mod native;
#[cfg(all(
    target_os = "macos",
    any(feature = "installed", feature = "test-channel"),
    not(test)
))]
pub(crate) use native::{confirm_launch, worker};
#[cfg(all(
    target_os = "macos",
    any(feature = "installed", feature = "test-channel"),
    not(test)
))]
pub(super) use native::{eligible, prepare};

fn stable_version(value: &str) -> Option<Version> {
    let v = Version::parse(value).ok()?;
    (v.pre.is_empty() && v.build.is_empty() && v.major.max(v.minor).max(v.patch) <= 99_999_999)
        .then_some(v)
}

fn test_version(value: &str) -> Option<Version> {
    let v = Version::parse(value).ok()?;
    let beta = v.pre.as_str().strip_prefix("beta.")?;
    (v.major == 0
        && v.minor == 3
        && v.patch <= u16::MAX as u64
        && v.build.is_empty()
        && beta.len() <= 8
        && !beta.starts_with('0')
        && !beta.is_empty()
        && beta.bytes().all(|b| b.is_ascii_digit()))
    .then_some(v)
}

// The worker accepts only a staging nonce and the target version. A separate
// commit byte is sent after the UI rechecks focus, activity and pending saves.
fn request(text: &str, test_channel: bool) -> Option<(&str, Version)> {
    let (token, version) = text.strip_suffix('\n')?.split_once(' ')?;
    if token.len() != 32 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if test_channel {
        return test_version(version).map(|version| (token, version));
    }
    stable_version(version).map(|version| (token, version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    const DISPLAY: &str = "Identifier=run.devos.resona\nTeamIdentifier=A987654321\nAuthority=Developer ID Application: Resona\nAuthority=Apple Root CA\n# designated => identifier \"run.devos.resona\" and anchor apple generic";
    const ASSESS: &str = "source=Notarized Developer ID";
    #[test]
    fn no_user_paths_or_extra_commands_in_worker_requests() {
        let token = "12341234123412341234123412341234";
        assert_eq!(
            request(&format!("{token} 0.1.22\n"), false),
            Some((token, Version::new(0, 1, 22)))
        );
        for invalid in [
            "/Applications/Resona.app",
            "../arbitrary",
            "short",
            "fffffffffffffffffffffffffffffff/",
        ] {
            assert!(request(&format!("{invalid} 0.1.22\n"), false).is_none());
        }
        for invalid in [
            "0.1.22-beta.16",
            "0.1.22+1",
            "0.1.22\nCOMMIT",
            "0.1.22 /tmp",
            "0.100000000.1",
        ] {
            assert!(request(&format!("{token} {invalid}\n"), false).is_none());
        }
    }
    #[test]
    fn test_worker_accepts_only_numbered_native_betas() {
        let request_for = |v: &str| format!("12341234123412341234123412341234 {v}\n");
        assert!(request(&request_for("0.3.0-beta.7"), true).is_some());
        assert!(request(&request_for("0.3.7-beta.1"), true).is_some());
        #[cfg(feature = "test-channel")]
        assert!(request(&request_for(env!("CARGO_PKG_VERSION")), true).is_some());
        for v in [
            "0.3.0",
            "0.3.65536-beta.1",
            "0.2.1-beta.3",
            "0.3.0-beta.0",
            "0.3.0-beta.07",
            "0.3.0-beta.7+other",
            "0.3.0-beta.8\nCOMMIT",
        ] {
            assert!(request(&request_for(v), true).is_none());
        }
    }

    #[test]
    fn developer_id_requires_notarization_and_publisher_identity() {
        assert!(signed_identity(DISPLAY, ID, "0.1.21", ASSESS).is_some());
        for text in [
            DISPLAY.replace("A987654321", "not set"),
            DISPLAY.replace("run.devos.resona", "run.devos.resona.test"),
            DISPLAY.replace("Developer ID Application: ", "Resona Local Signing"),
            DISPLAY.replace("Apple Root CA", "unknown"),
            DISPLAY.replace("# designated => ", ""),
            format!("{DISPLAY}\nTeamIdentifier=ABCD123456"),
        ] {
            assert!(signed_identity(&text, ID, "0.1.21", ASSESS).is_none());
        }
        for bad in [
            "0.1.22-beta.16",
            "0.1.22+1",
            "0.1.02",
            "1.2",
            "0.100000000.1",
        ] {
            assert!(signed_identity(DISPLAY, ID, bad, ASSESS).is_none());
        }
        assert!(signed_identity(DISPLAY, "run.devos.resona.test", "0.1.22", ASSESS).is_none());
        assert!(
            signed_identity(DISPLAY, ID, "0.1.22", "source=Unnotarized Developer ID").is_none()
        );
    }
    #[test]
    fn rejects_downgrade_changed_installation_team_and_wrong_target() {
        let identity = |v| signed_identity(DISPLAY, ID, v, ASSESS).unwrap();
        let old = identity("0.1.21");
        let target = Version::new(0, 1, 22);
        let mut new = identity("0.1.22");
        assert!(same_upgrade(&old, &new, &target, "0.1.21"));
        assert!(!same_upgrade(&old, &new, &target, "0.1.20"));
        assert!(!same_upgrade(&old, &new, &Version::new(0, 1, 23), "0.1.21"));
        assert!(!same_upgrade(&old, &old, &old.version, "0.1.21"));
        assert!(!same_upgrade(&new, &old, &old.version, "0.1.22"));
        new.team = "Z987654321".to_string();
        assert!(!same_upgrade(&old, &new, &target, "0.1.21"));
    }
    #[test]
    fn failed_launch_restores_the_original_once() {
        let events = RefCell::new(Vec::new());
        let result = replace_and_reopen(
            || {
                events.borrow_mut().push("swap");
                Ok(())
            },
            |updated| {
                events
                    .borrow_mut()
                    .push(if updated { "new" } else { "old" });
                if updated { Err("launch") } else { Ok(()) }
            },
        );
        assert_eq!(result, Err("launch"));
        assert_eq!(*events.borrow(), ["swap", "new", "swap", "old"]);
        assert_eq!(
            replace_and_reopen(
                || Err("swap"),
                |updated| {
                    assert!(!updated);
                    Ok(())
                }
            ),
            Err("swap")
        );
        assert_eq!(
            replace_and_reopen(
                || Ok::<_, ()>(()),
                |updated| {
                    assert!(updated);
                    Ok(())
                }
            ),
            Ok(())
        );
    }
}
