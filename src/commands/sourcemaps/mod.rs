//! `mothtrap sourcemaps`: upload the source maps of a release, or list the
//! stored maps of a release.
//!
//! The server stores only the maps, never the minified JS files. The name of
//! a map is the URL prefix and the file name of the upload part, for example
//! `~/build/assets/app-3f9c.js.map`. The server matches the map to the JS
//! file with the same name without `.map`.

pub mod list;
pub mod local;
pub mod place;
pub mod upload;
