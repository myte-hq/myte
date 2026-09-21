macro_rules! impl_singleton_entry {
    ($entry:ty, $field:ident, $singular:literal, $plural:literal, $article:literal, $icon:expr) => {
        impl crate::campaign::Entry for $entry {
            const SINGULAR: &str = $singular;
            const PLURAL: &str = $plural;
            const ARTICLE: &str = $article;
            type Address = crate::campaign::Singleton;

            fn icon() -> &'static str {
                $icon
            }
            fn find<'a>(_: &Self::Address, c: &'a crate::campaign::Campaign) -> Option<&'a Self> {
                Some(&c.$field)
            }
            fn find_mut<'a>(
                _: &Self::Address,
                c: &'a mut crate::campaign::Campaign,
            ) -> Option<&'a mut Self> {
                Some(&mut c.$field)
            }
        }
    };
}
pub(crate) use impl_singleton_entry;

macro_rules! impl_address {
    ($target:ty, $type:ty, $field:ident) => {
        impl crate::campaign::Addressable for $target {
            type Address = $type;
            fn get_address(&self) -> &Self::Address {
                &self.$field
            }
        }
    };
}
pub(crate) use impl_address;

macro_rules! impl_singleton_address {
    ($target:ty) => {
        impl crate::campaign::Addressable for $target {
            type Address = crate::campaign::Singleton;
            fn get_address(&self) -> &Self::Address {
                &crate::campaign::Singleton
            }
        }
    };
}
pub(crate) use impl_singleton_address;
