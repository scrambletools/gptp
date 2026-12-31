# Changelog

## [Unreleased]

- gptp: a grandmaster whose Syncs come without Follow_Ups now times out.
  The Sync receipt timeout starts afresh once a Sync's Follow_Up came, and
  a Follow_Up more than one Sync interval late is left out.
- gptp: a Pdelay_Req sent late no longer brings the next one closer than
  90% of the interval.
- gptpd: waits 10 ms at most for a transmit time stamp, not 20 ms, so one
  that never comes leaves time to answer a Pdelay_Req within 15 ms.
- gptpd: a bridge running a working clock writes its time on each wired
  port's own hardware clock to `/run/gptpd/INTERFACE.d1.time`, for
  transmission gates, which run by that clock.
- raw-ether 0.2.4: on macOS, `broker` takes capture devices, set up, from a
  helper outside the App Sandbox, for apps in it. `Device` and `Capture`
  open them for a socket, a stream or sending.
- raw-ether 0.2.4: `Capture::receive` and `Capture::ready` return an error
  once when a capture's interface goes down. They ignored it, so every wait
  returned at once and a program waiting in a loop took a whole CPU.

raw-ether 0.2.3 on crates.io, which also has gptpd 0.2.5's
`stamped::wait_any` and `StampedSocket::transmit_time`.

- raw-ether: with the new `ethernet-channel` feature, sockets on macOS are
  Ethernet channels of the Network framework rather than `/dev/bpf*`, so
  they work in the App Sandbox. `Blocked::Entitlement` says when the app
  is not signed for them.
- raw-ether: on macOS an interface whose address the system keeps back,
  as macOS 27 does, has the one its controller gives, where it does.

## [0.2.5] - 2026-12-28

gptpd 0.2.5's packages.

- gptpd: a port whose interface is set down no longer takes a whole CPU.
  The kernel leaves an error on the port's socket, which made every wait
  return at once until something took it. At gptpd's real-time priority
  that could starve the rest of the system.
- raw-ether: `stamped::wait_any` takes that error off the socket, and
  `StampedSocket::transmit_time` returns it.
- gptpd: a working clock's record says none once three Sync intervals
  pass without a Sync, some 23 ms, rather than holding the last line.
  With each port's role configured the Sync receipt timeout never ended
  the line, so it held for as long as the link stayed up, and then 5 s
  more. Domain 0's record holds as before.
- gptp: a Sync receipt timeout ends the line followed
  (`Relay::time_line`, `Relay::last_sync`), also where
  externalPortConfigurationEnabled keeps the port receiving.
- gptp: where externalPortConfigurationEnabled sets each port's role, a
  Sync with no time stamp no longer starts the Sync receipt timeout
  afresh (`Relay::handle_unstamped_sync`): no timeout changes a role
  there, so the 24 Syncs held only kept a line with no time behind it,
  some 187 ms on a working clock. Domain 0 holds as before.
- gptp 0.3.0 on crates.io, with the working clock gptpd 0.2.4 runs:
  `relay::Config` and `link::Config` gained fields (`domain`,
  `ptp_timescale`, `external_port_configuration`, `major_sdo_id`), so a
  struct literal names them or ends with `..Config::new(clock)` and
  `..link::Config::default()`. raw-ether stays at 0.2.2.

## [0.2.4] - 2026-11-27

gptpd 0.2.4's packages.

- gptpd: `working-clock timetransmitter|timereceiver|passive` in a
  port's file runs domain 1, a working clock, beside domain 0: ARB time
  from the grandmaster's own oscillator, each port's role configured
  with no BTCA, links measured by the Common Mean Link Delay Service 32
  times a second and Sync 128 times a second
  (`working-clock-sync-interval`). An end station writes its time to
  `/run/gptpd/INTERFACE.d1.time`. Off by default; a port given no role
  sends nothing of it. Two systems simulated back to back lock within
  32 ms of the link coming up; it has not yet run on hardware.
- gptp: `relay::Config::working_clock` and `Relay::set_external_role`,
  externalPortConfigurationEnabled; `relay::Config`'s `domain`,
  `ptp_timescale` and `external_port_configuration`; `link::Config`'s
  `major_sdo_id` with `link::CMLDS`; `time::domain_path` and
  `time::Reader::open_domain`.
- gptp 0.2.2, raw-ether 0.2.2: each crate has its own README, about
  that crate, and carries both license texts. Both took the workspace's
  README, about gptpd, which names files not in either crate.

## [0.2.3] - 2026-11-24

gptpd 0.2.3's packages.

- gptpd: `ftm-share yes` in an access point's 802.11 port's file
  answers every associated station asking for FTM, one burst at a time,
  the radio's stamping moved to the station each burst goes to. A
  station asking during another's burst is answered as it ends, if
  within 10 ms. Moving the stamping took 0.15 ms on an AX210, and the
  first frame after it was stamped. no, the default, answers only the
  station measured.
- gptp: `Relay::handle_ftm_request_from`, an FTM Request from a station
  other than the port's own; a timetransmitter port serves the bursts
  asked for in turn.
- gptpd: an 802.11 port's clock is compared with the LocalClock by its
  own rule. A radio's clock reads in whole microseconds through a read
  some 12 us long, so the 1 us that tells a wired card's clock was set
  restarted the comparison about 70 times an hour, each restart leaving
  a short line that set off the next. A reading more than 4 us off the
  line is now left out, and a second of readings off it restarts it.
  Its line is fitted over 16 s rather than 2 s: over 2 s it moved up
  to 1.6 us as each reading came, which a station measuring over FTM
  took as a step in the grandmaster's time.
- raw-ether: `Comparison::keeping`, a comparison whose line is fitted
  over a span other than 2 s.
- gptpd: an 802.11 port's line steps with its clock when the clock
  steps by whole wraps of the card's 32-bit microsecond counter, as
  iwlwifi's does when it counts a wrap for a time stamp handed over
  more than 5 ms late. The line was restarted only after ten readings
  off it, about 6 s at a radio's share of slow readings, while FTM
  frames carried times 4295 s off.
- raw-ether: `Comparison::step`, moving every comparison kept with a
  clock set by a step known exactly.
- gptpd: a radio's time stamp more than 10 s from its clock's last
  reading has the port compared at once before it is used, so a stamp
  taken after a wrap counted between readings is put on the LocalClock
  by the stepped line, not one 4295 s off. A frame whose times still
  stand that far, as from both sides of the step, is taken as never
  acked.
- raw-ether: `Comparison::last_at`, when the clock compared read for
  the last comparison kept.
- gptpd: `ftm-move-on SECONDS` in an 802.11 port's file: a station
  asking for FTM takes the port from the one measured once that one has
  sent no FTM Request for so long. The radio stamps one station's frames
  at a time, and a station that never asked held the port for hours
  while another's FTM went unanswered. 0, the default, keeps the first
  station while it stays associated.
- gptp: `Relay::await_grandmaster`: after a restart, the grandmaster
  followed before is taken as soon as it is the best heard, and any
  other only once the Announce receipt timeout has passed from the first
  port asCapable.
- gptpd: `wait-for-grandmaster yes` in a bridge's own file
  (/etc/gptpd/BRIDGE.conf) has it wait so for the grandmaster it keeps
  in /var/lib/gptpd/BRIDGE.grandmaster, written as each is taken; not
  in /run/gptpd, which systemd empties as the unit stops. A neighbor
  reaching the grandmaster only through the bridge makes itself
  grandmaster while gptpd restarts, and was followed until the
  grandmaster's own Announce came: 0.85 s and 27 ms in two restarts.
  Off by default.
- gptpd: `ack-offset`, nanoseconds added to each Ack's arrival as an
  802.11 port's radio stamped it, from /etc/gptpd/INTERFACE.conf, the
  one setting a bridge reads from an 802.11 port's file. An AX210's FTM
  frames come out with the Ack about 0.5 us too soon after the frame, so
  a station measuring from them takes the round trip as below 0 and
  drops it.

## [0.2.2] - 2026-11-16

gptpd 0.2.2's packages.

- gptpd: while this system stands in as grandmaster for one whose Syncs
  stopped, its record keeps the line it followed, for up to 5 s as
  while none is heard, and the first Sync back is weighed against it. A
  switch that stops sending Sync for a moment no longer starts a
  generation, nor, where its first Sync back was stamped late, steps
  the time out and back.
- gptpd: a line more than 1 us later than the last is held back, as one
  more than 5 us earlier is. A card stamping Syncs late stamps the next
  about as late, and a line taking each within 5 us crept 9 us later
  over two Syncs, then stepped back. gptpd also logs a line that creeps
  more than 2 us in a second without any Sync held back.
- gptp: `Relay::set_followed_line`, the grandmaster's time as the
  application follows it. A takeover carries it on rather than the last
  Sync's time, so a Sync the application held back, as one an I210
  stamped late, never reaches the time base.
- gptpd: the status socket goes on taking clients where a thread for
  one cannot start: that client goes, logged, and the next is served.
  The thread taking clients ended there before, and the socket refused
  every client after. Its threads have 64 KiB stacks now.
- gptpd: where RLIMIT_MEMLOCK binds, finite and without CAP_IPC_LOCK as
  in an unprivileged container, only what is mapped at the start is
  locked in RAM, and the limit is logged. Locking what is mapped later
  too counted each thread's whole stack and each new piece of heap
  against the limit, and past it threads could not start.

## [0.2.1] - 2026-11-14

gptpd 0.2.1's packages.

- gptpd: `sync-receipt-timeout`, an end station's syncReceiptTimeout in
  Sync intervals (802.1AS-2020 10.7.3.1), 3 by default. A switch that
  stops sending Sync for a second or so after a Pdelay exchange it
  doubts makes the end station grandmaster for that second at 3; 16
  rides it out.
- gptp: `Relay::handle_unstamped_sync`. A Sync from the grandmaster that
  came without a time stamp starts the Sync receipt timeout afresh, for
  up to eight timeouts' worth in a row, so a card that drops a few
  stamps no longer makes the system grandmaster while a better one is
  heard. An I210 receiving another stream drops several a second.
- gptpd: a line that moved later, its Sync stamped late, is held back
  5 s whatever later Syncs say; one that moved earlier is still taken
  once a later Sync says the same. An I210 gives a frame the next one's
  stamp, so a Sync comes late, never early, and alike for Syncs in a
  row while a stream's frames keep step with them.

## [0.2.0] - 2026-11-12

gptpd 0.2.0's packages; gptp 0.2.0, raw-ether 0.1.1 and raw-ether 0.2.0
on crates.io.

- raw-ether: `broker::Kind::Launch`, a raw packet socket whose frames
  carry launch times on CLOCK_TAI (SO_TXTIME, its drops reported on the
  error queue), for the ETF queue discipline to hand to a card that sends
  each at its time, as the Intel I210 does. It takes CAP_NET_ADMIN as
  well, so a helper granted only CAP_NET_RAW answers EPERM, and an older
  one EINVAL; `broker::open` gives PermissionDenied for it, naming
  CAP_NET_ADMIN and the program to grant it to. `broker::Kind` is now
  `#[non_exhaustive]`, a breaking change.
- gptp: the FTM responder follows up a frame with its times alone where
  the relay has no Follow_Up for it yet, so a station that only ranges
  still measures; Timing Measurement still waits for the Follow_Up. A
  station asking no Min Delta FTM gets its frames spaced to fit the
  burst it asked for, not 20 ms apart, which held 2 of the 8 an ESP32
  asks for in 32 ms.
- gptp: `dot11`, gPTP over 802.11 links (802.1AS-2020 clause 12):
  Timing Measurement and Fine Timing Measurement frames carrying the
  Follow_Up element of 12.7, both ends of each exchange, and
  `Relay::set_wireless`, which makes a port an 802.11 port towards one
  station.
- raw-ether: `wifi`, 802.11 Action frames through nl80211 on Linux with
  the radio's times; a hardware clock whose driver has no
  PTP_SYS_OFFSET_EXTENDED is read between two readings of the system
  clock. iwlwifi's radio clock has none, and its
  PTP_SYS_OFFSET_PRECISE is a firmware command of about 1 ms that
  logs a line each time.
- gptpd: Wi-Fi ports, their station taken from hostapd or
  wpa_supplicant, and `--wifi-support`. A Wi-Fi port's radio is opened
  each time the port comes up: hostapd stopping takes the frames gptpd
  registered for, and a radio opened before hostapd starts is a
  station's. Run as an access point with one station, which follows it
  leaving and rejoining; nothing measured yet, as the station does not
  range.
- gptpd's status names a Wi-Fi port's station, so a beacon carrier
  sending its own Announce leaves that station to gptpd and the station
  hears one Announce for the port.
- gptpd reads each port's operstate, not its carrier. Reading carrier
  waits for RTNL, and while a Wi-Fi driver restarting its firmware held
  that for 3 s, no port sent a Sync or answered a Pdelay.
- gptp: `Relay::handle_unstamped` and `Link::distrust_response`. A frame
  that came without a hardware time stamp, from a card that stamps every
  frame, leaves the frame before it distrusted: an I210 can give one
  frame the next one's time. A distrusted Pdelay exchange is left out of
  the delay and the rate, up to `ALLOWED_DISTRUSTED_EXCHANGES` in a row,
  and a distrusted Sync's time is not taken.
- gptpd: `follow-tai yes` keeps an end station's hardware clock near
  CLOCK_TAI, slewing its rate a little after each comparison and setting
  it only at a start, after its driver reset it or when CLOCK_TAI
  stepped, never as grandmaster, so a card that sends frames at launch
  times on it (ETF offload) sends them on time. gptpd's own model runs on
  a free clock, the hardware clock less the steering, so its Pdelay,
  lines, jump checks and generations go on as before; only the record
  goes back to the hardware clock. No by default.
- gptp 0.2.0: `time::Mapping::tai`, how far the hardware clock stands
  from CLOCK_TAI where gptpd keeps it there, in two octets the record
  had spare, so readers of version 1 records read it as before. A new
  public field, so code that builds a Mapping changes.
- raw-ether 0.1.1: `HardwareClock::step`.
- gptpd chooses an access point's station once hostapd has it
  associated. nl80211 tells of a new station at authentication, before
  hostapd has its extended capabilities, and gptpd took it for one that
  measures neither way until it left.
- gptpd counts the event messages it leaves out for coming without a
  time stamp, in its log and status. At a Sync timeout it tells the
  port's frames of the last second: how long after the last of its type
  the card stamped each one received, each Pdelay_Resp's turnaround,
  and the stamps sent that never came back.
- gptpd tells each Sync or Pdelay_Req from a neighbor that its card
  stamped more than 1 ms off the interval its header gives, a few a
  minute, with counts in the status. Beside an early Pdelay_Req it
  tells how soon the Pdelay_Resp to it left, and beside a late Sync
  when its Follow_Up says it left, so a Sync sent late tells from one
  stamped late. A switch's two timers colliding so came before each of
  its Sync timeouts on the bench.
- gptpd reads an end station's card's time stamping again at each Sync
  timeout and says whether it still stamps every frame: another program
  can change that for every program. Bridges skip the read, which takes
  RTNL.
- raw-ether 0.1.1: `stamped::setting` and `Setting`, how an interface
  stamps now.

## [0.1.0] - 2026-10-31

The first release: gptp and raw-ether on crates.io, and gptpd's packages.

- gptp: IEEE 802.1AS without I/O: messages, the link's Pdelay, a
  time-aware relay and an end station, grandmaster capability with
  802.1AS-2020's defaults, Milan's gPTP rules, the AVB Lite PTP profile
  and its fallback, and the time record and status gptpd gives
  applications, with their readers behind the `std` feature. It builds
  without std.
- raw-ether: raw Ethernet on Linux, macOS and Windows, with hardware time
  stamps, PTP hardware clocks and captures, split out of avb-net.
- gptpd: runs gptp with hardware time stamps on a Linux bridge's ports or
  as an end station (`gptpd@<interface>`), never stepping or slewing a
  hardware clock. Applications read the grandmaster's time from
  `/run/gptpd/<interface>.time` and its state from
  `/run/gptpd/<interface>.sock`. Packages for Debian, Ubuntu and Fedora
  on x86_64, ARM64 and RISC-V, and a PKGBUILD.
- gptpd leaves out, and logs, a Pdelay exchange or Sync whose frame may
  carry the next frame's time, as an I210 can give it. It does so with
  gptp's `Relay::handle_unstamped`, which reaches crates.io in gptp's
  next release.
