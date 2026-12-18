//! Users and groups.

// What the code `export_module` generates uses, by name.
#[allow(clippy::wildcard_imports)]
use rhai::plugin::*;

#[derive(Clone)]
pub struct User {
    name: String,
    uid: u32,
}

#[derive(Clone)]
pub struct Group {
    name: String,
    gid: u32,
    members: Vec<String>,
}

/// Users and groups.
#[export_module]
pub mod functions {
    use rhai::INT;

    use nix::unistd::{self, Uid};
    use rhai::Array;

    use crate::error::Error;

    /// A user, by their name and number.
    pub type User = super::User;
    /// A group, by its name and number.
    pub type Group = super::Group;

    /// The user the script runs as.
    #[rhai_fn(return_raw)]
    pub fn current() -> Result<User, Box<EvalAltResult>> {
        let uid = Uid::current();
        let user = unistd::User::from_uid(uid)
            .map_err(|source| Error::Lookup {
                what: format!("user {uid}"),
                source: source.into(),
            })?
            .ok_or_else(|| Error::NoUser(uid.as_raw()))?;
        Ok(User {
            name: user.name,
            uid: uid.as_raw(),
        })
    }

    /// The group of that name, or ().
    #[rhai_fn(return_raw)]
    pub fn group(name: &str) -> Result<Dynamic, Box<EvalAltResult>> {
        let group = unistd::Group::from_name(name).map_err(|source| Error::Lookup {
            what: format!("group {name}"),
            source: source.into(),
        })?;
        Ok(group.map_or(Dynamic::UNIT, |group| {
            Dynamic::from(Group {
                name: group.name,
                gid: group.gid.as_raw(),
                members: group.mem,
            })
        }))
    }

    #[rhai_fn(get = "name", pure)]
    pub fn user_name(user: &mut User) -> String {
        user.name.clone()
    }

    #[rhai_fn(get = "uid", pure)]
    pub fn uid(user: &mut User) -> INT {
        INT::from(user.uid)
    }

    #[rhai_fn(get = "name", pure)]
    pub fn group_name(group: &mut Group) -> String {
        group.name.clone()
    }

    #[rhai_fn(get = "gid", pure)]
    pub fn gid(group: &mut Group) -> INT {
        INT::from(group.gid)
    }

    /// The users the group lists, not those whose primary group it is.
    #[rhai_fn(get = "members", pure)]
    pub fn members(group: &mut Group) -> Array {
        group.members.iter().cloned().map(Dynamic::from).collect()
    }

    /// Whether the user of that name is in the group: the group lists them, or
    /// it is their primary group. False for a user who does not exist.
    #[rhai_fn(global, pure, return_raw)]
    pub fn has_user(group: &mut Group, user: &str) -> Result<bool, Box<EvalAltResult>> {
        if group.members.iter().any(|member| member == user) {
            return Ok(true);
        }
        let found = unistd::User::from_name(user).map_err(|source| Error::Lookup {
            what: format!("user {user}"),
            source: source.into(),
        })?;
        Ok(found.is_some_and(|found| found.gid.as_raw() == group.gid))
    }
}

pub fn module() -> Module {
    exported_module!(functions)
}
