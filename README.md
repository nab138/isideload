# isideload

[![Build isideload](https://github.com/nab138/isideload/actions/workflows/build.yml/badge.svg)](https://github.com/nab138/isideload/actions/workflows/build.yml)

A Rust library for sideloading iOS applications using an Apple ID. Used in [CrossCode](https://github.com/nab138/CrossCode) and [iloader](https://iloader.app).

### isidecli

A simple command line interface for sideloading iOS apps and interacting with Apple Developer APIs using isideload, as well as some various utilities. Install with `cargo install isidecli`. See [examples/cli](examples/cli) for more information.

## Usage

**You must call `isideload::init()` at the start of your program to ensure that errors are properly reported.** If you don't, errors related to network requests will not show any details.

A full example is available is in [examples/minimal](examples/minimal/).

## Performance

isideload performes reasonably quick, but not as fast as it could be. I designed the codebase in such a way that it should be easy to implement more parallelism and caching in the future. This is relatively low priority for me however, since shipping features is more important.

## Licensing

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.

## Credits

isideload is only possible because of the work of many other open source developers and reverse engineers. Some of the most directly relevant projects are listed here, but this is not a comprehensive list.

- [Sideloader](https://github.com/Dadoum/Sideloader) by [Dadoum](https://github.com/Dadoum): The main reference used for this crate, to see how apple's private developer endpoints work
- [apple-codesign-quick](https://github.com/Dadoum/apple-codesign-quick) by [Dadoum](https://github.com/Dadoum): Codesigner and macho parsing
- [Impactor](https://github.com/claration/Impactor) by [claration](https://github.com/claration): Code for entitlement handling, v1 developer apis, and converting certs to p12.
- [idevice](https://github.com/jkcoxson/idevice) by [jkcoxson](https://github.com/jkcoxson): iDevice communication
