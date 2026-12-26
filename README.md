# PitChief

A crew chief and spotter for Le Mans Ultimate, written in Rust. It runs natively
on Linux and Windows, reads the game's own telemetry, and speaks using the
CrewChief voice pack you already have.

It is a separate program from CrewChief, not a port: there is no Wine prefix to
break when something updates, and nothing to reinstall after a game or Proton
update.

<p align="center">
  <img src="docs/pitchief.png" width="460" alt="PitChief in a demo race: session, Ask the chief and the radio log">
</p>

## Getting it

There's no ready-made download here yet, so it's built from source. You need
[Rust](https://rustup.rs), then:

```sh
sudo apt install build-essential cmake clang pkg-config
git clone https://github.com/djpek/PitChief
cd PitChief
cargo build --release
./target/release/pitchief
```

## Running it

**Linux**: `./target/release/pitchief`. The game's shared memory has to be visible at
`/dev/shm/LMU_Data`; LMU runs under Proton, so that needs a shared memory bridge.

**Windows**: run `pitchief.exe` while LMU is running.

`--demo` runs a pretend six-car race so you can hear and see everything without
starting the game.

## Asking the chief

Hold a wheel or button-box button, ask, let go: the chief answers in its own voice.
Set the button with **Set talk button** in the "Ask the chief" panel (press the button
on your wheel when asked). Speech is turned into text on your PC with whisper.cpp; the
model (about 140 MB) downloads the first time, or is shared with LMU Chat if you have it.

You can ask about fuel, gaps (ahead / behind), position, last and best lap, time or laps
left, tyre wear and temperatures, damage, and do a radio check. You can also ask about another
driver by name: "what's the fastest lap of Matos?", "where's Matos?", "gap to Matos". The buttons under "Ask
without talking" ask the same things with a click. Voice asking is Linux-only for now.

## Voice pack

PitChief plays the recordings CrewChief downloads (its `Sounds` folder, the one
containing `voice` and `fx`). It looks in the usual places, including
`~/linux-simracing-utils/pfx/.../AppData/Local/CrewChiefV4/Sounds` on Linux and
`%LOCALAPPDATA%\CrewChiefV4\Sounds` on Windows. If it can't find one, paste the
folder into the Voice card and press Use. The recordings are not included here
and belong to the CrewChief project.

Without a pack, calls still appear in the radio log; they just aren't spoken.

## What it calls

- Spotter: car left / right, three wide, still there, clear
- Session start, green flag, how your start went
- Class position changes
- Lap times, personal and session bests
- Gaps ahead and behind in your class
- Fuel: laps left, half tank, half distance, about to run out
- Tyres: hot, cold, worn
- Blue flags, sector yellows, full course yellow
- Time and laps remaining, last lap, finish
- Faster classes coming up behind
- Pit exit traffic
- Damage, punctures, overheating
- Penalties and track limits
- Rain starting and stopping

Each one has its own switch. If "car left" is called for a car on your right,
turn on **Swap spotter sides**.

Not in this version: pit strategy
advice, and games other than LMU.

## Settings

Saved to `~/.config/PitChief/settings.json` (Linux) or
`%APPDATA%\PitChief\settings.json` (Windows).

## Building

    cargo build --release                                   # this machine
    cargo build --release --target x86_64-pc-windows-gnu    # Windows, from Linux

On Linux, sound goes out through `pacat` or `pw-play` (or `aplay` as a last
resort), which Mint already has.

## License

[Apache License 2.0](LICENSE): free to use, change and share, including commercially.
If you share PitChief or something based on it, keep the license and the
[NOTICE](NOTICE) file, which credits Dj vrYT, and say which files you changed.
The SN Pro font is under the SIL Open Font License (`assets/OFL.txt`).
