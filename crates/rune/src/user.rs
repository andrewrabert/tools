//! Users and groups.

use std::ffi::CString;

use nix::unistd::{self, Gid, Uid};
use rune::runtime::Protocol;
use rune::{Any, ContextError, Module};

use crate::error::Error;

#[derive(Any)]
#[rune(item = ::user)]
struct User {
    #[rune(get)]
    name: String,
    #[rune(get, copy)]
    uid: u32,
    gid: Gid,
}

impl User {
    /// The names of the groups the user is in, their primary group included.
    #[rune::function(keep)]
    fn groups(&self) -> Result<Vec<String>, Error> {
        let failed = |source: nix::Error| Error::Lookup {
            what: format!("the groups of {}", self.name),
            source: source.into(),
        };
        let name = CString::new(self.name.as_str()).map_err(|_| failed(nix::Error::EINVAL))?;
        let mut groups = unistd::getgrouplist(&name, self.gid)
            .map_err(failed)?
            .into_iter()
            .map(|gid| {
                let group = unistd::Group::from_gid(gid).map_err(failed)?;
                Ok(group.map_or_else(|| gid.to_string(), |group| group.name))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        groups.sort_unstable();
        Ok(groups)
    }
}

#[derive(Any)]
#[rune(item = ::user)]
struct Group {
    #[rune(get)]
    name: String,
    #[rune(get, copy)]
    gid: u32,
    members: Vec<String>,
}

#[rune::function]
fn current() -> Result<User, Error> {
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
        gid: user.gid,
    })
}

#[rune::function]
fn group(name: &str) -> Result<Option<Group>, Error> {
    let group = unistd::Group::from_name(name).map_err(|source| Error::Lookup {
        what: format!("group {name}"),
        source: source.into(),
    })?;
    Ok(group.map(|group| Group {
        name: group.name,
        gid: group.gid.as_raw(),
        members: group.mem,
    }))
}

/// Users and groups.
#[rune::module(::user)]
pub fn module() -> Result<Module, ContextError> {
    let mut module = Module::from_meta(self::module_meta)?;
    module.ty::<User>()?;
    module.function_meta(User::groups__meta)?;
    module.ty::<Group>()?;
    module.field_function(&Protocol::GET, "members", |group: &Group| {
        group.members.clone()
    })?;
    module.function_meta(current)?;
    module.function_meta(group)?;
    Ok(module)
}
