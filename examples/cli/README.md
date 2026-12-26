# isidecli

A simple CLI for sideloading iOS apps and interacting with Apple Developer APIs using isideload.

Install:
`cargo install isidecli`

```bash
Sideload iOS apps and interact with developer APIs

Usage: isidecli [OPTIONS] <COMMAND>

Commands:
  device    Sideloading related iDevice utilities
  auth      Log in or out of your Apple account
  account   Interact with Apple Developer APIs
  sideload  Sideload apps
  sign      Sign .IPA files
  help      Print this message or the help of the given subcommand(s)

Options:
  -l, --log-level <LOG_LEVEL>  The log level to use, defaults to INFO if not specified [possible values: error, warn, info, debug, trace]
  -h, --help                   Print help
  -V, --version                Print version
```
