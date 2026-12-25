#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Access {
    Unknown,
    #[cfg(test)]
    Read,
}
impl Access {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unchecked",
            #[cfg(test)]
            Self::Read => "read_only",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Interface {
    pub vid: u16,
    pub pid: u16,
    pub number: u16,
    pub access: Access,
    pub descriptor: bool,
}

pub(super) fn inventory() -> io::Result<Vec<Interface>> {
    let mut list: Vec<_> = super::hidraw::inventory()?
        .iter()
        .map(|d| Interface {
            vid: d.id.0,
            pid: d.id.1,
            number: d.number().unwrap_or(255),
            access: Access::Unknown,
            descriptor: d.descriptor().is_some_and(|data| !data.is_empty()),
        })
        .collect();
    list.sort_unstable();
    Ok(list)
}

