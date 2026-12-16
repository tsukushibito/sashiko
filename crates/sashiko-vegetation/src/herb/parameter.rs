//! Numeric controls shared by the recipe validator and authoring front ends.
use super::{Error, HerbDesign, HerbKind};

macro_rules! parameters {
    ($kind:ident; $( $id:ident, $key:ident, $bounds:expr, $precision:literal; )*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Parameter { $( $id, )* }

        impl Parameter {
            pub const ALL: &'static [Self] = &[$( Self::$id, )*];

            pub fn name(self) -> &'static str {
                match self { $( Self::$id => stringify!($key), )* }
            }
            pub fn precision(self) -> usize {
                match self { $( Self::$id => $precision, )* }
            }
            pub fn range(self, $kind: HerbKind) -> [f32; 2] {
                match self { $( Self::$id => $bounds, )* }
            }
            pub fn read(self, d: &HerbDesign) -> f32 {
                match self { $( Self::$id => d.$key as f32, )* }
            }
            pub fn set(self, d: &mut HerbDesign, value: f32) -> Result<(), Error> {
                if !self.applies(d.herb) {
                    return Err(Error::Invalid(self.name()));
                }
                self.check(d.herb, value)?;
                match self { $( Self::$id => d.$key = value as _, )* }
                Ok(())
            }
        }
    };
}

parameters! {
    kind;
    Height,     height,     [0.06, 1.8],                 3;
    Spread,     spread,     [0.04, 1.6],                 3;
    Width,      width,      [0.004, 0.5],                3;
    Shoots,     shoots,     [1., kind.shoot_limit() as f32], 0;
    Arch,       arch,       [0., 1.],                    2;
    Twist,      twist,      [0., 1.],                    2;
    Maturity,   maturity,   [0., 1.],                    2;
    Senescence, senescence, [0., 1.],                    2;
    Petals,     petals,     kind.petals(),               0;
    Bloom,      bloom,      [0., 1.],                    2;
}
impl Parameter {
    pub fn applies(self, kind: HerbKind) -> bool {
        kind.is_flower() || !matches!(self, Self::Petals | Self::Bloom)
    }
    pub(super) fn check(self, kind: HerbKind, v: f32) -> Result<(), Error> {
        let [lo, hi] = self.range(kind);
        if !(lo..=hi).contains(&v) || self.precision() == 0 && v.fract() != 0. {
            return Err(Error::Invalid(self.name()));
        }
        Ok(())
    }
}
