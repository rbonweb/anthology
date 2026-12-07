//! The owner inbox: what needs the owner, as one Markdown file per item under
//! `<repo>/.anthology/inbox/`. `item` is the file format, `store` the folder and its writes, `hook`
//! the text that tells the lead about answers. `anthology inbox` is the command line; the VS Code
//! extension reads and writes the same files. See `docs/inbox.md`.

pub mod hook;
pub mod item;
pub mod store;

#[cfg(test)]
mod tests;

pub use hook::notice;
pub use store::Inbox;
