//! Which rule each marker names, in little memory: a text can hold millions
//! of markers of a few rules.

/// The rule name of each marker, in the order the markers appear.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleNames {
    /// Each name once, in the order it first appears.
    names: Vec<String>,
    /// For each marker, which of `names` it is.
    markers: Vec<u32>,
}

impl RuleNames {
    /// Adds the name of the next marker's rule.
    pub fn push(&mut self, name: &str) {
        let known = self.names.iter().position(|n| n == name);
        let at = known.unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        });
        // More names than a `u32` counts do not fit in memory.
        self.markers.push(u32::try_from(at).unwrap_or(u32::MAX));
    }

    /// Adds the names of the markers that follow.
    pub fn append(&mut self, more: Self) {
        if self.is_empty() {
            *self = more;
        } else {
            more.iter().for_each(|name| self.push(name));
        }
    }

    /// How many markers there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.markers.len()
    }

    /// Whether there is no marker.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.markers.is_empty()
    }

    /// The name of each marker's rule, in order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        let at = self.markers.iter().map(|at| *at as usize);

        at.filter_map(|at| self.names.get(at).map(String::as_str))
    }
}

impl<S: AsRef<str>> FromIterator<S> for RuleNames {
    fn from_iter<I: IntoIterator<Item = S>>(names: I) -> Self {
        let mut all = Self::default();
        names.into_iter().for_each(|name| all.push(name.as_ref()));

        all
    }
}

impl<const N: usize> PartialEq<[&str; N]> for RuleNames {
    fn eq(&self, other: &[&str; N]) -> bool {
        self.iter().eq(other.iter().copied())
    }
}

#[cfg(test)]
mod tests;
