#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2025-2026 Tremors and contributors

"""Generate a self-contained synthetic offline music library for Mixdio screenshots & testing.

Zero external dependencies (Python 3 standard library only). Creates:
- Multiple multi-genre lossless albums with real embedded ID3v2.4 metadata
- Hi-Res 24-bit / 96 kHz studio master WAV tracks
- Native 1-bit DSD64 (.dsf) tracks with embedded ID3v2.4 metadata
- A single-file CUE sheet live concert album (Concert.cue + Concert.wav)
- Line-timed LRC, enhanced word-timed LRC, and TTML lyric sidecar files
- Procedural 512x512 colorful album cover artwork (cover.png) for dynamic UI color washes

Usage:
    python3 mixdio-app/scripts/generate-demo-library.py --output /tmp/mixdio-demo-library
"""

from __future__ import annotations

import argparse
import math
import shutil
import struct
import zlib
from pathlib import Path


# ---------------------------------------------------------------------------
# Pure-stdlib ID3v2.4 tag builder (UTF-8 frames for WAV `id3 ` & DSF trailer)
# ---------------------------------------------------------------------------


def _syncsafe_u32(value: int) -> bytes:
    return bytes(
        [
            (value >> 21) & 0x7F,
            (value >> 14) & 0x7F,
            (value >> 7) & 0x7F,
            value & 0x7F,
        ]
    )


def build_id3v24(
    *,
    title: str,
    artist: str,
    album: str,
    album_artist: str | None = None,
    genre: str = "",
    year: int | None = None,
    track: int | None = None,
    track_total: int | None = None,
    disc: int = 1,
    composer: str = "",
    label: str = "",
) -> bytes:
    frames: list[bytes] = []

    def add_text(frame_id: str, text: str) -> None:
        if not text:
            return
        payload = b"\x03" + text.encode("utf-8")  # 0x03 = UTF-8
        frames.append(
            frame_id.encode("ascii")
            + _syncsafe_u32(len(payload))
            + b"\x00\x00"
            + payload
        )

    add_text("TIT2", title)
    add_text("TPE1", artist)
    add_text("TPE2", album_artist or artist)
    add_text("TALB", album)
    add_text("TCON", genre)
    if year is not None:
        add_text("TDRC", str(year))
    if track is not None:
        trck = f"{track}/{track_total}" if track_total else str(track)
        add_text("TRCK", trck)
    add_text("TPOS", str(disc))
    add_text("TCOM", composer)
    add_text("TPUB", label)

    body = b"".join(frames)
    header = b"ID3" + bytes([4, 0, 0]) + _syncsafe_u32(len(body))
    return header + body


# ---------------------------------------------------------------------------
# Pure-stdlib PNG generator (512x512 vibrant procedural album artwork)
# ---------------------------------------------------------------------------


def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def write_cover_png(
    path: Path,
    top_rgb: tuple[int, int, int],
    bot_rgb: tuple[int, int, int],
    accent_rgb: tuple[int, int, int],
    style: str = "vinyl",
    size: int = 384,
) -> None:
    cx = cy = size * 0.5
    outer_r = size * 0.34
    inner_r = size * 0.11
    ring_r = size * 0.25

    rows = bytearray()
    for y in range(size):
        rows.append(0)  # filter type None
        fy = y / (size - 1)
        dy = y - cy
        dy2 = dy * dy
        for x in range(size):
            fx = x / (size - 1)
            t = 0.65 * fy + 0.35 * fx
            r = top_rgb[0] + (bot_rgb[0] - top_rgb[0]) * t
            g = top_rgb[1] + (bot_rgb[1] - top_rgb[1]) * t
            b = top_rgb[2] + (bot_rgb[2] - top_rgb[2]) * t

            dx = x - cx
            dist = math.sqrt(dx * dx + dy2)

            if style == "vinyl":
                if dist <= inner_r:
                    r, g, b = 18.0, 18.0, 22.0
                elif dist <= outer_r:
                    groove = 1.0 + 0.04 * math.sin(dist * 0.7)
                    r = min(255.0, accent_rgb[0] * groove)
                    g = min(255.0, accent_rgb[1] * groove)
                    b = min(255.0, accent_rgb[2] * groove)
            elif style == "rings":
                if abs(dist - ring_r) < size * 0.012 or abs(dist - outer_r * 0.92) < size * 0.008:
                    r, g, b = float(accent_rgb[0]), float(accent_rgb[1]), float(accent_rgb[2])
            elif style == "orb":
                glow = math.exp(-((dist / (size * 0.32)) ** 2))
                r = r * (1.0 - glow * 0.85) + accent_rgb[0] * glow * 0.85
                g = g * (1.0 - glow * 0.85) + accent_rgb[1] * glow * 0.85
                b = b * (1.0 - glow * 0.85) + accent_rgb[2] * glow * 0.85
            elif style == "horizon":
                band = math.exp(-(((fy - 0.56) / 0.14) ** 2))
                r = r * (1.0 - band * 0.7) + accent_rgb[0] * band * 0.7
                g = g * (1.0 - band * 0.7) + accent_rgb[1] * band * 0.7
                b = b * (1.0 - band * 0.7) + accent_rgb[2] * band * 0.7
                if dist < size * 0.18 and dy < 0:
                    r, g, b = float(accent_rgb[0]), float(accent_rgb[1]), float(accent_rgb[2])

            rows.append(max(0, min(255, int(r))))
            rows.append(max(0, min(255, int(g))))
            rows.append(max(0, min(255, int(b))))

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0)
    idat = zlib.compress(bytes(rows), level=6)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", idat)
        + _png_chunk(b"IEND", b"")
    )
    path.write_bytes(png)


# ---------------------------------------------------------------------------
# Audio writers: PCM WAV (16-bit & 24-bit) with embedded ID3v2.4 + DSD64 .dsf
# ---------------------------------------------------------------------------


def write_wav_pcm(
    path: Path,
    *,
    duration_secs: float,
    sample_rate: int = 44100,
    bit_depth: int = 16,
    base_freq: float = 220.0,
    id3_bytes: bytes | None = None,
) -> None:
    """Write a stereo PCM WAV by tiling a seamless 1-second phase-locked harmonic pad."""
    channels = 2
    bytes_per_sample = bit_depth // 8
    total_frames = int(sample_rate * duration_secs)
    # Snap frequencies to integer Hz so a 1-second tile loops seamlessly with zero clicks
    f0 = max(40, round(base_freq))
    f1 = round(f0 * 1.25)
    f2 = round(f0 * 1.5)
    tile_frames = min(sample_rate, total_frames)
    tile = bytearray(tile_frames * channels * bytes_per_sample)
    max_val = (1 << (bit_depth - 1)) - 1
    two_pi_over_sr = 2.0 * math.pi / sample_rate

    offset = 0
    for i in range(tile_frames):
        ang = i * two_pi_over_sr
        left = (
            0.22 * math.sin(f0 * ang)
            + 0.12 * math.sin(f1 * ang)
            + 0.08 * math.sin(f2 * ang)
        )
        right = (
            0.22 * math.sin(f0 * ang + 0.15)
            + 0.12 * math.sin(f1 * ang + 0.30)
            + 0.08 * math.sin(f2 * ang + 0.45)
        )
        for sample in (left, right):
            iv = max(-max_val, min(max_val, int(sample * max_val)))
            if bit_depth == 16:
                struct.pack_into("<h", tile, offset, iv)
                offset += 2
            elif bit_depth == 24:
                tile[offset : offset + 3] = (iv & 0xFFFFFF).to_bytes(3, "little", signed=False)
                offset += 3
            else:
                raise ValueError(f"Unsupported bit depth: {bit_depth}")

    repeats, rem_frames = divmod(total_frames, tile_frames)
    frame_bytes = channels * bytes_per_sample
    pcm_data = bytes(tile) * repeats + bytes(tile[: rem_frames * frame_bytes])

    fmt_chunk = struct.pack(
        "<4sIHHIIHH",
        b"fmt ",
        16,
        1,  # PCM
        channels,
        sample_rate,
        sample_rate * frame_bytes,
        frame_bytes,
        bit_depth,
    )
    data_chunk = b"data" + struct.pack("<I", len(pcm_data)) + pcm_data
    if len(pcm_data) % 2 == 1:
        data_chunk += b"\x00"

    extra = b""
    if id3_bytes:
        padded = id3_bytes + (b"\x00" if len(id3_bytes) % 2 == 1 else b"")
        extra = b"id3 " + struct.pack("<I", len(id3_bytes)) + padded

    riff_size = 4 + len(fmt_chunk) + len(data_chunk) + len(extra)
    header = b"RIFF" + struct.pack("<I", riff_size) + b"WAVE"
    path.write_bytes(header + fmt_chunk + data_chunk + extra)


def write_dsf_dsd64(
    path: Path,
    *,
    duration_secs: float = 3.0,
    freq_hz: float = 440.0,
    id3_bytes: bytes | None = None,
) -> None:
    """Write a valid 2-channel 1-bit DSD64 (2.8224 MHz) .dsf file via tiled delta-sigma blocks."""
    channels = 2
    dsd_rate = 2_822_400
    block_size = 4096
    total_bits = int(dsd_rate * duration_secs)
    total_bytes_per_ch = ((total_bits + 7) // 8 + block_size - 1) // block_size * block_size
    blocks = total_bytes_per_ch // block_size

    # Generate 4 blocks (~46 ms) of clean 1st-order delta-sigma audio and tile across the stream
    tile_blocks = min(4, blocks)
    phase_inc = 2.0 * math.pi * freq_hz / dsd_rate
    phase = 0.0
    integrator = 0.0
    tile_chunks = bytearray()
    for _ in range(tile_blocks):
        ch0 = bytearray(block_size)
        for bi in range(block_size):
            byte_val = 0
            for bit in range(8):
                target = 0.35 * math.sin(phase)
                phase += phase_inc
                if integrator <= target:
                    byte_val |= 1 << bit
                    integrator += 1.0 - target
                else:
                    integrator += -1.0 - target
            ch0[bi] = byte_val
        tile_chunks.extend(ch0)
        tile_chunks.extend(ch0)

    full_tile = bytes(tile_chunks)
    repeats, rem_blocks = divmod(blocks, tile_blocks)
    data = full_tile * repeats + full_tile[: rem_blocks * channels * block_size]

    dsd_chunk_size = 28
    fmt_chunk_size = 52
    data_chunk_size = 12 + len(data)
    id3_offset = dsd_chunk_size + fmt_chunk_size + data_chunk_size if id3_bytes else 0
    total_file_size = (
        dsd_chunk_size + fmt_chunk_size + data_chunk_size + (len(id3_bytes) if id3_bytes else 0)
    )

    dsd_chunk = struct.pack("<4sQQQ", b"DSD ", dsd_chunk_size, total_file_size, id3_offset)
    fmt_chunk = struct.pack(
        "<4sQIIIIIIQII",
        b"fmt ",
        fmt_chunk_size,
        1,  # format version
        0,  # DSD raw
        2,  # stereo
        channels,
        dsd_rate,
        1,  # LSB-first 1-bit
        total_bits,
        block_size,
        0,
    )
    data_header = struct.pack("<4sQ", b"data", data_chunk_size)
    path.write_bytes(dsd_chunk + fmt_chunk + data_header + data + (id3_bytes or b""))


# ---------------------------------------------------------------------------
# Demo library catalog
# ---------------------------------------------------------------------------


def generate_demo_library(output: Path, *, overwrite: bool = False) -> None:
    if output.exists():
        if not overwrite:
            raise FileExistsError(
                f"Output directory already exists: {output} (pass --overwrite to replace)"
            )
        shutil.rmtree(output)
    output.mkdir(parents=True, exist_ok=True)

    standard_albums = [
        {
            "artist": "Aether & Pulse",
            "album": "Midnight Frequencies",
            "genre": "Electronic",
            "year": 2025,
            "label": "Nocturne Tape Works",
            "cover": ((32, 34, 118), (118, 22, 82), (218, 78, 108), "vinyl"),
            "tracks": [
                ("Neon Horizon", 26.0, 220.0),
                ("Glass Resonance", 25.0, 246.94),
                ("Quiet Signal", 24.0, 196.0),
                ("Afterglow Drift", 25.0, 261.63),
            ],
        },
        {
            "artist": "Kuroi Sound",
            "album": "Velvet Telemetry",
            "genre": "Jazz Fusion",
            "year": 2026,
            "label": "Harbor Pressing",
            "cover": ((54, 40, 132), (16, 108, 118), (94, 192, 196), "vinyl"),
            "tracks": [
                ("Subway Brass", 25.0, 233.08),
                ("Night Shift Groove", 24.0, 207.65),
                ("Last Train Home", 26.0, 185.0),
            ],
        },
        {
            "artist": "Nora Vance",
            "album": "Cedar & Strings",
            "genre": "Indie Folk",
            "year": 2024,
            "label": "Timberline Records",
            "cover": ((148, 66, 30), (194, 128, 34), (236, 198, 140), "vinyl"),
            "tracks": [
                ("Rain on Pine", 25.0, 293.66),
                ("Lantern Harbor", 24.0, 261.63),
                ("Autumn Porch", 26.0, 220.0),
            ],
        },
        {
            "artist": "Aether & Pulse",
            "album": "Analog Dawn",
            "genre": "Ambient",
            "year": 2026,
            "label": "Nocturne Tape Works",
            "cover": ((20, 92, 128), (22, 134, 92), (210, 204, 124), "vinyl"),
            "tracks": [
                ("First Light Tape", 24.0, 174.61),
                ("Warm Static", 25.0, 196.0),
                ("Coastal Fog", 26.0, 220.0),
            ],
        },
    ]

    for album in standard_albums:
        folder = output / album["artist"] / album["album"]
        folder.mkdir(parents=True, exist_ok=True)
        top_rgb, bot_rgb, accent_rgb, style = album["cover"]
        write_cover_png(folder / "cover.png", top_rgb, bot_rgb, accent_rgb, style=style)
        total = len(album["tracks"])
        for idx, (title, secs, freq) in enumerate(album["tracks"], start=1):
            id3 = build_id3v24(
                title=title,
                artist=album["artist"],
                album=album["album"],
                genre=album["genre"],
                year=album["year"],
                track=idx,
                track_total=total,
                label=album["label"],
            )
            write_wav_pcm(
                folder / f"{idx:02d} - {title}.wav",
                duration_secs=secs,
                sample_rate=44100,
                bit_depth=16,
                base_freq=freq,
                id3_bytes=id3,
            )

    # Synced LRC (line-timed + word-timed) and TTML lyric sidecars
    (output / "Aether & Pulse" / "Midnight Frequencies" / "01 - Neon Horizon.lrc").write_text(
        "[00:00.50]<00:00.50>City <00:01.40>lights <00:02.20>across <00:03.10>the <00:03.80>glass\n"
        "[00:05.50]<00:05.50>Static <00:06.60>fading <00:07.80>into <00:08.90>gold\n"
        "[00:11.00]<00:11.00>Every <00:12.00>signal <00:13.20>holds <00:14.20>the <00:15.00>night\n"
        "[00:17.50]<00:17.50>Drift <00:18.80>beyond <00:20.20>the <00:21.20>quiet <00:22.40>line\n",
        encoding="utf-8",
    )
    (output / "Aether & Pulse" / "Midnight Frequencies" / "02 - Glass Resonance.ttml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<tt xmlns="http://www.w3.org/ns/ttml">\n'
        "  <body>\n"
        "    <div>\n"
        '      <p begin="00:00.500" end="00:06.500">'
        '<span begin="00:00.500" end="00:02.000">Glass </span>'
        '<span begin="00:02.000" end="00:03.400">and </span>'
        '<span begin="00:03.400" end="00:06.500">resonance</span></p>\n'
        '      <p begin="00:07.000" end="00:13.500">'
        '<span begin="00:07.000" end="00:09.000">Echoes </span>'
        '<span begin="00:09.000" end="00:11.000">through </span>'
        '<span begin="00:11.000" end="00:13.500">the room</span></p>\n'
        '      <p begin="00:14.000" end="00:21.500">'
        '<span begin="00:14.000" end="00:16.200">Clear </span>'
        '<span begin="00:16.200" end="00:18.500">local </span>'
        '<span begin="00:18.500" end="00:21.500">timing every beat</span></p>\n'
        "    </div>\n"
        "  </body>\n"
        "</tt>\n",
        encoding="utf-8",
    )
    (output / "Kuroi Sound" / "Velvet Telemetry" / "01 - Subway Brass.ttml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<tt xmlns="http://www.w3.org/ns/ttml">\n'
        "  <body>\n"
        "    <div>\n"
        '      <p begin="00:00.800" end="00:07.500">Warm horn lines beneath the midnight rails</p>\n'
        '      <p begin="00:08.000" end="00:15.500">Silver reflections on the platform tiles</p>\n'
        '      <p begin="00:16.000" end="00:23.000">One last chorus before the doors close</p>\n'
        "    </div>\n"
        "  </body>\n"
        "</tt>\n",
        encoding="utf-8",
    )
    (output / "Nora Vance" / "Cedar & Strings" / "01 - Rain on Pine.lrc").write_text(
        "[00:01.00]Soft rain falling on the cedar roof\n"
        "[00:07.50]Open strings hum in the quiet room\n"
        "[00:14.50]Lantern light steady through the dusk\n",
        encoding="utf-8",
    )

    # Hi-Res 24-bit / 96 kHz Studio Master album
    hires_dir = output / "Studio Masters" / "Velvet Horizon (24-96)"
    hires_dir.mkdir(parents=True, exist_ok=True)
    write_cover_png(
        hires_dir / "cover.png",
        (68, 48, 34),
        (194, 134, 40),
        (244, 198, 102),
        style="rings",
    )
    for idx, (title, freq) in enumerate(
        [("Midnight Master", 261.63), ("Analog Drift", 293.66)], start=1
    ):
        id3 = build_id3v24(
            title=title,
            artist="Studio Masters",
            album="Velvet Horizon (24-96)",
            genre="Audiophile Reference",
            year=2026,
            track=idx,
            track_total=2,
            composer="Studio Mastering Lab",
            label="Master Reference 96k",
        )
        write_wav_pcm(
            hires_dir / f"{idx:02d} - {title}.wav",
            duration_secs=4.0,
            sample_rate=96000,
            bit_depth=24,
            base_freq=freq,
            id3_bytes=id3,
        )

    # Native 1-bit DSD64 (.dsf) archive album
    dsd_dir = output / "DSD Archive" / "Direct Tape Master"
    dsd_dir.mkdir(parents=True, exist_ok=True)
    write_cover_png(
        dsd_dir / "cover.png",
        (14, 52, 68),
        (24, 148, 132),
        (110, 240, 210),
        style="orb",
    )
    dsd_id3 = build_id3v24(
        title="Tape Transfer (DSD64)",
        artist="DSD Archive",
        album="Direct Tape Master",
        genre="Classical Reference",
        year=2026,
        track=1,
        track_total=1,
        label="Pure 1-Bit Masters",
    )
    write_dsf_dsd64(
        dsd_dir / "01 - Tape Transfer (DSD64).dsf",
        duration_secs=3.0,
        freq_hz=329.63,
        id3_bytes=dsd_id3,
    )

    # Single-file CUE sheet live album
    cue_dir = output / "Royal Ensemble" / "Live at Symphony Hall"
    cue_dir.mkdir(parents=True, exist_ok=True)
    write_cover_png(
        cue_dir / "cover.png",
        (96, 26, 48),
        (28, 22, 46),
        (238, 174, 94),
        style="horizon",
    )
    write_wav_pcm(
        cue_dir / "Concert.wav",
        duration_secs=32.0,
        sample_rate=44100,
        bit_depth=16,
        base_freq=220.0,
    )
    (cue_dir / "Concert.cue").write_text(
        'REM GENRE Classical\n'
        'REM DATE 2025\n'
        'PERFORMER "Royal Ensemble"\n'
        'TITLE "Live at Symphony Hall"\n'
        'FILE "Concert.wav" WAVE\n'
        '  TRACK 01 AUDIO\n'
        '    TITLE "I. Overture in Brass"\n'
        '    PERFORMER "Royal Ensemble"\n'
        '    INDEX 01 00:00:00\n'
        '  TRACK 02 AUDIO\n'
        '    TITLE "II. Nocturne for Strings"\n'
        '    PERFORMER "Royal Ensemble"\n'
        '    INDEX 01 00:08:00\n'
        '  TRACK 03 AUDIO\n'
        '    TITLE "III. Scherzo Finale"\n'
        '    PERFORMER "Royal Ensemble"\n'
        '    INDEX 01 00:16:00\n'
        '  TRACK 04 AUDIO\n'
        '    TITLE "IV. Encore in D"\n'
        '    PERFORMER "Royal Ensemble"\n'
        '    INDEX 01 00:24:00\n',
        encoding="utf-8",
    )


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Generate a synthetic offline demo music library for Mixdio screenshots & testing."
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        default=Path.cwd() / "mixdio-demo-library",
        help="Destination directory for generated audio, artwork, CUE, and lyric files.",
    )
    parser.add_argument(
        "--overwrite",
        action="store_true",
        help="Replace the destination directory if it already exists.",
    )
    args = parser.parse_args()
    generate_demo_library(args.output, overwrite=args.overwrite)
    print(f"Generated Mixdio demo library in: {args.output.resolve()}")
    print("Point Mixdio -> Add music folder (or MIXDIO_DATA_DIR for an isolated session) to this folder.")


if __name__ == "__main__":
    main()
