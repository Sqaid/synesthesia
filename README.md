<div align="center">

<img src="assets/icon.svg" width="112" alt="Synesthesia logo: five colored sound bars that form an eye">

# Synesthesia

**Turn any YouTube link into a sound on your Stream Deck, GoXLR, keyboard, MIDI pad or soundboard.**

[**Download for Windows**](https://github.com/Sqaid/synesthesia/releases/latest/download/Synesthesia.exe) · [What's new](https://github.com/Sqaid/synesthesia/releases) · [Report a bug](https://github.com/Sqaid/synesthesia/issues)

Windows 10 and 11 · Free and open source

</div>

![The main window: a YouTube link, a Stream Deck page with free and used keys, and the sounds that were added](docs/main.png)

Paste a link and press **Add**. Synesthesia downloads the sound of the video, trims it if you want, saves it as WAV, MP3, FLAC or M4A, and puts it on the next free key. It is one small program that needs no other downloader and no administrator rights.

## Get started

1. Download [`Synesthesia.exe`](https://github.com/Sqaid/synesthesia/releases/latest/download/Synesthesia.exe) and open it.
2. Choose **Full** or **Lite**. It is then in your Start menu and on your desktop.
3. Paste a YouTube link, or press your hotkey while you watch a video.

Windows may say that it doesn't know the program, because it isn't signed with a paid certificate. Choose **More info**, then **Run anyway**.

## Edit your sounds

![The editor: a colorful waveform with handles for the start and end, and buttons for the effects](docs/editor.png)

- **Trim** by dragging the handles. Hold one still for a second, and the waveform zooms in so you can place it exactly.
- **Remove silence** cuts the empty part at the start and end.
- **Remove pops** takes out clicks.
- **Trim for Discord soundboard** cuts a sound to 5 seconds and saves it as an MP3, so Discord accepts it. Upload it in Discord under Server Settings, Soundboard.
- **File format** is up to you: WAV or MP3 for most uses, or FLAC and M4A. Choose it next to **Trim first** for new sounds, or here for one sound. You can change it any time.
- **Normalize** makes every sound about as loud as the others.
- **Deep fry**, **Nuke it** and **Extreme low quality** ruin a sound on purpose.

The original is always kept, so you can undo an effect or trim it differently later.

## Put them on your device

Synesthesia finds the devices you have and lists them under **Device**.

| Device | What it needs |
| --- | --- |
| Stream Deck, and other devices in the Stream Deck app | A recent version of the Stream Deck app |
| GoXLR (not the Mini, which has no sample buttons) | [GoXLR Utility](https://github.com/GoXLR-on-Linux/goxlr-utility), running |
| Keyboards, macro pads and mice | Nothing, or their own software set to send a keyboard shortcut |
| MIDI pads and controllers | Nothing |

- **Choose a key** by clicking a free one, or let Synesthesia take the next. A key that is taken is never replaced.
- **New page** makes a page on your Stream Deck, with arrows back and forth and the page number. This also happens by itself when a page is full.
- **Thumbnail on the key** shows the picture of the video on your Stream Deck.
- **The button at the top** opens the Stream Deck app, the software of your device, or any program you choose.

A Stream Deck and a GoXLR play the sounds themselves. For keyboards and MIDI pads, Synesthesia has to be running. It stays next to the clock when you close the window, and it can start with Windows.

## Use them in your soundboard

![Voicemod chosen as the device, with the three steps to add a sound](docs/soundboard.png)

The virtual soundboards you have are listed under **Device** too.

| Soundboard | How a sound gets there |
| --- | --- |
| Soundpad (full version) | By itself |
| Voicemod, Hindsight, Resanance, Soundux, EXP Soundboard | The soundboard opens and the sound is copied. Add a sound there, press Ctrl+V and then Enter |
| Any other | The same, after you choose its program under **Another soundboard** |

Hindsight's soundboard has to be switched on in its settings first.

## Grab the video you are watching

![Settings, with a hotkey for the link of the video you are watching and a button for the Stream Deck](docs/settings.png)

Choose a hotkey in Settings and press it while a YouTube video is open. Synesthesia opens with the link filled in. You can put the same thing on your Stream Deck as a button, which also works when Synesthesia is closed.

It works with Firefox, Chrome, Edge and browsers made from them, for the video in the tab that is showing.

## Full or Lite

You choose one when you install, and can switch in Settings at any time.

| | Full | Lite |
| --- | :---: | :---: |
| Download, trim, effects and file formats | ✓ | ✓ |
| Hotkey for the video you are watching | ✓ | ✓ |
| Stream Deck, GoXLR, keyboard and MIDI pads | ✓ | |
| Virtual soundboards | ✓ | |

**Lite** is only a downloader and editor. It saves your sounds in a folder, in the format you choose, and leaves your devices alone.

![The Lite version, with only a link, a download button and your sounds](docs/lite.png)

## Good to know

- Your sounds are normal sound files in `Music\Synesthesia`, so any other program can use them.
- Synesthesia tells you when there is a new version, and installs it when you press **Update**.
- It talks only to YouTube for the sounds and to GitHub for new versions. It has no account and collects nothing.
- Found a bug? Press **Report a bug** in Settings. It opens a report here with your version filled in.
- Private, age-limited and live videos can't be downloaded.
- YouTube changes things from time to time. If downloads stop working, look for a new version.
- MIDI pads, macro pads, Voicemod and Soundpad haven't been tried with the real thing yet. If you have one, [tell us how it goes](https://github.com/Sqaid/synesthesia/issues).

## Contributors

- [Sqaid](https://github.com/Sqaid): idea, design decisions and testing
- [Claude](https://claude.com/claude-code), an AI by Anthropic: code and this page

## Made with

[wry, tao and tray-icon](https://github.com/tauri-apps), [Symphonia](https://github.com/pdeljanov/Symphonia) (MPL 2.0), [ureq](https://github.com/algesten/ureq), and `WebView2Loader.dll` by Microsoft. The window itself is shown by Microsoft Edge WebView2, which is part of Windows 11 and most copies of Windows 10.

Not connected to YouTube, Elgato, TC Helicon, the GoXLR Utility or the makers of the soundboards. Only download what you are allowed to use. The sounds in the pictures are samples.

## License

[GPL-3.0](LICENSE). You may use, change and share it. If you share a changed version, share its code under the same license.
