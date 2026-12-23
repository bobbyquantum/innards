use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// Identifies a widget from one frame to the next. Its state (scroll
/// position, animation, focus, …) is stored under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub(crate) u64);

impl Id {
    pub fn new(source: impl Hash) -> Self {
        Self(0x1d_5eed).with(source)
    }
    /// A child id.
    pub fn with(self, source: impl Hash) -> Self {
        let mut h = DefaultHasher::new();
        self.0.hash(&mut h);
        source.hash(&mut h);
        Self(h.finish())
    }
}

/// What a widget is called in its scope, before the scope is known.
#[derive(Clone, Copy, Debug)]
pub(crate) enum IdSource {
    Local(u64),
    Global(Id),
}

impl IdSource {
    pub fn new(source: impl Hash) -> Self {
        Self::Local(Id::new(source).0)
    }
    pub fn resolve(self, ui: &super::Ui) -> Id {
        match self {
            Self::Local(h) => ui.id(h),
            Self::Global(id) => id,
        }
    }
}
