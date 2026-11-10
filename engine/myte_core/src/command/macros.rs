//! Shorthand for defining [`Command`](crate::command::Command) types.
//!
//! [`command!`] and [`query!`] take the same labeled parts in a fixed order.
//! The bodies are inherent methods of the command, named by path:
//!
//! ```ignore
//! command! {
//!     /// Command: add a location to a region.
//!     pub struct AddLocationToRegion,
//!     args = {
//!         /// The location to add.
//!         location_id: Id<Location>,
//!     },
//!     description = "Add a location as part of a region.",
//!     icon = [icons::location(), icons::pin(), icons::region()],
//!     output = String,
//!     error = GraphError,
//!     summary = Self::summarize,
//!     invoke = Self::apply,
//! }
//!
//! impl AddLocationToRegion {
//!     fn summarize(&self, args: &AddLocationToRegionArgs, c: &Campaign) -> String;
//!     fn apply(&self, args: AddLocationToRegionArgs, c: &mut Campaign) -> Result<String, GraphError>;
//! }
//! ```
//!
//! By convention the methods are `summarize`, `apply` (command) and `read` (query).
//! Do not name them `summary`, `invoke` or `query`: these names belong to the traits.
//!
//! A [`query!`] has `query = ..` in place of `invoke = ..`, and its method takes `&'c Campaign`.
//! The `output` type may borrow from the campaign through the lifetime `'c`.
//! The `error` part is optional and defaults to [`Infallible`](std::convert::Infallible).
//!
//! The struct can carry fields, written in braces after its name, for variants of one command:
//! `pub struct Inspect { pub viewer: Viewer },`. The struct derives `Default`.
//!
//! The macro generates:
//! - the struct `X`, with `CMD_NAME` as `X` in snake_case,
//! - the args struct `XArgs`, exported to TypeScript in `shared/types/core/commands/`,
//! - the [`Command`](crate::command::Command) impl,
//! - the [`Invoke`](crate::command::Invoke) or [`Query`](crate::command::Query) impl.

/// The command struct: a unit struct, or a struct with the fields in braces.
macro_rules! command_struct {
    ($(#[$attr:meta])* $vis:vis $name:ident) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Copy, Default)]
        $vis struct $name;
    };
    ($(#[$attr:meta])* $vis:vis $name:ident { $($fields:tt)* }) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Default)]
        $vis struct $name { $($fields)* }
    };
}
pub(crate) use command_struct;

/// Generates the parts that [`command!`] and [`query!`] share.
macro_rules! command_common {
    (
        $(#[$struct_attr:meta])*
        $vis:vis struct $name:ident $({ $($fields:tt)* })?,
        args = {
            $(
                $(#[$attr:meta])*
                $field_vis:vis $field:ident: $ty:ty
            ),* $(,)?
        },
        description = $description:expr,
        icon = [$($icon:expr),+ $(,)?],
        summary = $summary:path $(,)?
    ) => {
        ::paste::paste! {
            $crate::command::command_struct! {
                $(#[$struct_attr])*
                $vis $name $({ $($fields)* })?
            }

            #[doc = " Args for the `" [<$name:snake>] "` command. See [`" $name "`]."]
            #[derive(
                Debug,
                Clone,
                serde::Serialize,
                serde::Deserialize,
                schemars::JsonSchema,
                ts_rs::TS,
            )]
            #[ts(export_to = "core/commands/", optional_fields = nullable)]
            pub struct [<$name Args>] {
                $(
                    $(#[$attr])*
                    $field_vis $field: $ty,
                )*
            }

            impl $crate::command::Command for $name {
                const CMD_NAME: &'static str = stringify!([<$name:snake>]);

                fn description(&self) -> String {
                    ($description).to_string()
                }

                fn icon(&self) -> std::borrow::Cow<'_, str> {
                    [$($icon),+].concat().into()
                }

                fn summary(&self, args: &Self::Args, campaign: &$crate::Campaign) -> String {
                    $summary(self, args, campaign)
                }
            }
        }
    };
}
pub(crate) use command_common;

/// The error type of a command; [`Infallible`](std::convert::Infallible) if not given.
macro_rules! command_error {
    () => {
        std::convert::Infallible
    };
    ($error:ty) => {
        $error
    };
}
pub(crate) use command_error;

/// Defines a command that may mutate the campaign. See the [module docs](self).
macro_rules! command {
    (
        $(#[$struct_attr:meta])*
        $vis:vis struct $name:ident $({ $($fields:tt)* })?,
        args = {
            $(
                $(#[$attr:meta])*
                $field_vis:vis $field:ident: $ty:ty
            ),* $(,)?
        },
        description = $description:expr,
        icon = [$($icon:expr),+ $(,)?],
        output = $output:ty,
        $(error = $error:ty,)?
        summary = $summary:path,
        invoke = $invoke:path $(,)?
    ) => {
        $crate::command::command_common! {
            $(#[$struct_attr])*
            $vis struct $name $({ $($fields)* })?,
            args = {
                $(
                    $(#[$attr])*
                    $field_vis $field: $ty,
                )*
            },
            description = $description,
            icon = [$($icon),+],
            summary = $summary,
        }

        ::paste::paste! {
            impl $crate::command::Invoke for $name {
                type Args = [<$name Args>];
                type Output<'c> = $output;
                type Error = $crate::command::command_error!($($error)?);

                fn invoke<'c>(
                    &self,
                    args: Self::Args,
                    campaign: &'c mut $crate::Campaign,
                ) -> Result<Self::Output<'c>, Self::Error> {
                    $invoke(self, args, campaign)
                }
            }
        }
    };
}
pub(crate) use command;

/// Defines a read-only command. See the [module docs](self).
macro_rules! query {
    (
        $(#[$struct_attr:meta])*
        $vis:vis struct $name:ident $({ $($fields:tt)* })?,
        args = {
            $(
                $(#[$attr:meta])*
                $field_vis:vis $field:ident: $ty:ty
            ),* $(,)?
        },
        description = $description:expr,
        icon = [$($icon:expr),+ $(,)?],
        output = $output:ty,
        $(error = $error:ty,)?
        summary = $summary:path,
        query = $query:path $(,)?
    ) => {
        $crate::command::command_common! {
            $(#[$struct_attr])*
            $vis struct $name $({ $($fields)* })?,
            args = {
                $(
                    $(#[$attr])*
                    $field_vis $field: $ty,
                )*
            },
            description = $description,
            icon = [$($icon),+],
            summary = $summary,
        }

        ::paste::paste! {
            impl $crate::command::Query for $name {
                type Args = [<$name Args>];
                type Output<'c> = $output;
                type Error = $crate::command::command_error!($($error)?);

                fn query<'c>(
                    &self,
                    args: Self::Args,
                    campaign: &'c $crate::Campaign,
                ) -> Result<Self::Output<'c>, Self::Error> {
                    $query(self, args, campaign)
                }
            }
        }
    };
}
pub(crate) use query;
