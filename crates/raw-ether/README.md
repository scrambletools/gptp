# raw-ether

Raw Ethernet on Linux, macOS and Windows: MAC addresses, the computer's
interfaces, frames of one ethertype, frames with the times the hardware
stamped on them, PTP hardware clocks, and capturing whole frames; on
Linux, also 802.11 Action frames with the radio's times. It moves frames
and reads clocks, and parses no payload: gPTP, MRP and AVTP are other
crates' business.

Without the default `std` feature only the address types remain, so
protocol crates built on them also run on microcontrollers.

It is the platform code of
[gptpd](https://github.com/scrambletools/gptp#gptpd), which runs
[gptp](https://crates.io/crates/gptp) on it.

## In the App Sandbox

On macOS a socket is a capture device, `/dev/bpf*`, which the App Sandbox
and so the App Store rule out. With the `ethernet-channel` feature it is
an Ethernet channel of Apple's Network framework, which they allow. The
app needs the entitlement
`com.apple.developer.networking.custom-protocol`, from a provisioning
profile with the Custom Network Protocol capability. While a channel is
open, macOS itself no longer gets the frames of that ethertype arriving
on the interface: with AVTP's, its own AVB stops answering.
`raw_ether::capture` and `raw_ether::stamped` do not use channels.

## License

MIT OR Apache-2.0, at your option.
