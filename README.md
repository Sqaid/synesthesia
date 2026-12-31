<div align="center">

<img src="assets/icon.svg" width="112" alt="Synesthesia logo: five colored sound bars that form an eye">

# Synesthesia

**Turn any YouTube link or sound file into a sound on your Stream Deck, GoXLR, keyboard, MIDI pad or soundboard.**

[**Download for Windows**](https://github.com/Sqaid/synesthesia/releases/latest/download/Synesthesia.exe) · [What's new](https://github.com/Sqaid/synesthesia/releases) · [Report a bug](https://github.com/Sqaid/synesthesia/issues)

Windows 10 and 11 · Free and open source

</div>

![The main window: a YouTube link, a Stream Deck page with free and used keys, and the sounds that were added](docs/main.png)

Paste a link and press **Download**. Synesthesia downloads the sound of the video and saves it as WAV, MP3, FLAC or M4A. Click the sound to edit it, then put it on a key. Sounds that are already on your PC work too. It is one small program that needs no other downloader and no administrator rights.

## Get started

1. Download [`Synesthesia.exe`](https://github.com/Sqaid/synesthesia/releases/latest/download/Synesthesia.exe) and open it.
2. Choose **Full** or **Lite**. It is then in your Start menu and on your desktop.
3. Paste a YouTube link, or press your hotkey while you watch a video.

Windows may say that it doesn't know the program, because it isn't signed with a paid certificate. Choose **More info**, then **Run anyway**.

## Use sounds from your PC

Press **Import**, or drop sound files anywhere on the window. Drop one on a free key to put it right there. Synesthesia opens MP3, WAV, FLAC, M4A, AAC, OGG and MP4 files, and never changes your own files.

## Share and back up your sounds

- **Send a pack to a friend:** press **Select**, click the sounds you want, then **Make a pack**. You get one zip file. Your friend can drop it on Synesthesia, or unpack it and use the sound files in any other program. The parts you cut out aren't in it, unless you choose to include the originals.
- **Back up everything** in Settings. One zip file holds all your sounds, their originals, your edits and your settings. **Restore** brings back what is missing and leaves the rest as it is. The pages and keys of your Stream Deck aren't in it, because its own app can back those up.

## Edit your sounds

![The editor: a colorful waveform with handles for the start and end, and buttons for the effects](docs/editor.png)

- **Trim** by dragging the handles. Hold one still for a second, and the waveform zooms in so you can place it exactly.
- **Remove silence** cuts the empty part at the start and end.
- **Remove pops** takes out clicks.
- **Trim for Discord soundboard** cuts a sound to 5 seconds and saves it as an MP3, so Discord accepts it. Drag the marked part to choose which 5 seconds you want. Upload it in Discord under Server Settings, Soundboard.
- **File format** is up to you: WAV or MP3 for most uses, or FLAC and M4A. Choose it next to **Download** for new sounds, or here for one sound. You can change it any time.
- **Normalize** makes every sound about as loud as the others.
- **Speed** and **Pitch** each have a slider, so you can make a sound slower, faster, higher or deeper.
- **Boost** makes a sound up to 20 dB louder without crackling, and **Fade** lets it start and end softly.
- **Deep fry**, **Nuke it** and **Low quality** ruin a sound on purpose. **Deep fry** and **Low quality** have a slider for how far they go.

The original is always kept, so you can undo an effect or trim it differently later.

## Put them on your device

Synesthesia finds the devices you have and lists them under **Device**.

| Device | What it needs |
| --- | --- |
| Stream Deck, and other devices in the Stream Deck app | A recent version of the Stream Deck app |
| GoXLR (not the Mini, which has no sample buttons) | [GoXLR Utility](https://github.com/GoXLR-on-Linux/goxlr-utility), running |
| Keyboards, macro pads and mice | Nothing, or their own software set to send a keyboard shortcut |
| MIDI pads and controllers | Nothing |

- **Click a key** with a sound to change its volume, trim or effects. This also works for keys you made in the Stream Deck app.
- **Drag a key** to move it, or onto another sound to swap them. To reach another page, hold it over the list of pages.
- **Use a sound on several keys**, each with its own edits, such as one plain and one deep-fried. Drag it from **Your sounds** onto a free key, or press **Add to another key** in the editor. A copy gets a name that tells it apart, such as "Air horn (fried)".
- **Sort and filter** your sounds by date added, length, file size, file format, or whether they are on a key.
- **Undo** the last change to a key or a sound with the button that appears, or with Ctrl+Z.
- **Put a sound on a key** by dragging it there from **Your sounds**, or open it and press **Add to Stream Deck**. If you click a free key before you download, the new sound goes straight on that key. A key that is taken is never replaced.
- **New page** makes a page on your Stream Deck, with arrows back and forth and the page number. This also happens by itself when a page is full.
- **Thumbnail on the key** shows the picture of the video on your Stream Deck.
- **The button at the top** opens the Stream Deck app, the software of your device, or any program you choose.

A Stream Deck and a GoXLR play the sounds themselves. For keyboards and MIDI pads, Synesthesia has to be running. It stays next to the clock when you close the window, and it can start with Windows.

## Use them in your soundboard

![Voicemod chosen as the device, with the three steps to add a sound](docs/soundboard.png)

The virtual soundboards you have are listed under **Device** too.

| Soundboard | How a sound gets there |
| --- | --- |
| Soundpad (full version) | Open the sound and press **Add to Soundpad** |
| Voicemod, Hindsight, Resanance, Soundux, EXP Soundboard | Open the sound and press **Add to Voicemod** (or yours). The soundboard opens and the sound is copied. Add a sound there, press Ctrl+V and then Enter |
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
| Download, import, trim, effects and file formats | ✓ | ✓ |
| Sound packs and backups | ✓ | ✓ |
| Hotkey for the video you are watching | ✓ | ✓ |
| Stream Deck, GoXLR, keyboard and MIDI pads | ✓ | |
| Virtual soundboards | ✓ | |

**Lite** is only a downloader and editor. It saves your sounds in a folder, in the format you choose, and leaves your devices alone.

![The Lite version, with only a link, a download button and your sounds](docs/lite.png)

## Good to know

- Your sounds are normal sound files in `Music\Synesthesia`, so any other program can use them.
- When Synesthesia opens, it looks for a new version. If there is one, it shows what is new, and you choose to update now or later. You can turn this off in Settings.
- It talks only to YouTube for the sounds and to GitHub for new versions. It has no account and collects nothing.
- Found a bug? Press **Report a bug** in Settings. It opens a report here with your version filled in.
- Private, age-limited and live videos can't be downloaded.
- YouTube changes things from time to time. If downloads stop working, look for a new version.
- MIDI pads, macro pads, Voicemod and Soundpad haven't been tried with the real thing yet. If you have one, [tell us how it goes](https://github.com/Sqaid/synesthesia/issues).

## Made with

[wry, tao and tray-icon](https://github.com/tauri-apps), [Symphonia](https://github.com/pdeljanov/Symphonia) (MPL 2.0), [ureq](https://github.com/algesten/ureq), and `WebView2Loader.dll` by Microsoft. The window itself is shown by Microsoft Edge WebView2, which is part of Windows 11 and most copies of Windows 10.

Not connected to YouTube, Elgato, TC Helicon, the GoXLR Utility or the makers of the soundboards. Only download what you are allowed to use. The sounds in the pictures are samples.

## License

[GPL-3.0](LICENSE). You may use, change and share it. If you share a changed version, share its code under the same license.
