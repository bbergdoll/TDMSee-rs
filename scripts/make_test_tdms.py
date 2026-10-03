#!/usr/bin/env python3
"""Generate a TDMS file that exercises the reader's data types, channel lengths,
metadata and segment layouts.

    python3 scripts/make_test_tdms.py ["testdata/TDMSee Test Coverage.tdms"]

No third-party packages. The output is committed as testdata/TDMSee Test
Coverage.tdms and backs the Rust integration tests (crates/tdms/tests). `build()`
also returns the expected channel contents so a separate reader can be checked
against it. Floating-point values come from the platform's libm, so a file
regenerated on another OS can differ from the committed one in the last bit.

Coverage
  * Every numeric type (int8..uint64, float32, float64) with min/max extremes,
    plus NaN, +/-Inf, -0.0 and subnormals.
  * Strings (empty, accented, CJK, quotes, newlines), booleans, timestamps.
  * Lengths 0, 1, 2, 7, 1 000 and 250 000, and a channel with no raw data at all.
  * Waveform metadata (wf_increment, wf_start_time, ...), SampleRate as an
    alternative, units, and properties of every TDMS property type.
  * Same-named channels in different groups with different values.
  * Unicode names and names containing apostrophes (escaped as '' in TDMS paths).
  * A group with properties but no channels.
  * Segment layouts: a raw-data-only segment holding two chunks, incremental
    metadata with "same as previous" raw indices and a channel added mid-file,
    an interleaved segment, and a big-endian segment.

Not covered: DAQmx raw data, complex numbers, extended-precision floats, and
float-with-unit types, which are rare and awkward to produce by hand.
"""
import datetime
import math
import struct
import sys

# Raw data type codes from the TDMS specification.
I8, I16, I32, I64, U8, U16, U32, U64, F32, F64 = 1, 2, 3, 4, 5, 6, 7, 8, 9, 10
STR, BOOL, TS = 0x20, 0x21, 0x44
FMT = {I8: 'b', I16: 'h', I32: 'i', I64: 'q', U8: 'B', U16: 'H', U32: 'I', U64: 'Q',
       F32: 'f', F64: 'd', BOOL: '?'}
SIZE = {I8: 1, I16: 2, I32: 4, I64: 8, U8: 1, U16: 2, U32: 4, U64: 8, F32: 4, F64: 8, BOOL: 1, TS: 16}

TOC_META, TOC_NEW_OBJ_LIST, TOC_RAW = 1 << 1, 1 << 2, 1 << 3
TOC_INTERLEAVED, TOC_BIG_ENDIAN = 1 << 5, 1 << 6
NO_RAW_DATA, SAME_AS_PREVIOUS = 0xFFFFFFFF, 0x00000000

EPOCH = datetime.datetime(1904, 1, 1, tzinfo=datetime.timezone.utc)
START = datetime.datetime(2026, 9, 22, 14, 30, 0, tzinfo=datetime.timezone.utc)


def ts(dt):
    """TDMS timestamp: (u64 fraction of a second in 2^-64 units, i64 seconds since 1904)."""
    delta = dt - EPOCH
    secs = delta.days * 86400 + delta.seconds
    frac = delta.microseconds * (1 << 64) // 1_000_000
    return frac, secs


def path(group=None, channel=None):
    q = lambda name: "'" + name.replace("'", "''") + "'"
    if group is None:
        return '/'
    return '/' + q(group) + ('' if channel is None else '/' + q(channel))


class Writer:
    def __init__(self, e):
        self.e = e  # '<' or '>'

    def u32(self, v): return struct.pack(self.e + 'I', v)
    def u64(self, v): return struct.pack(self.e + 'Q', v)

    def string(self, s):
        b = s.encode('utf-8')
        return self.u32(len(b)) + b

    def value(self, dtype, v):
        if dtype == STR:
            return self.string(v)
        if dtype == TS:
            return struct.pack(self.e + 'Qq', *ts(v))
        return struct.pack(self.e + FMT[dtype], v)

    def values(self, dtype, vals):
        if dtype == STR:
            encoded = [s.encode('utf-8') for s in vals]
            ends, total = [], 0
            for b in encoded:
                total += len(b)
                ends.append(total)
            return struct.pack(self.e + 'I' * len(ends), *ends) + b''.join(encoded)
        if dtype == TS:
            return b''.join(struct.pack(self.e + 'Qq', *ts(v)) for v in vals)
        return struct.pack(self.e + FMT[dtype] * len(vals), *vals)

    def raw_index(self, dtype, count, string_bytes=None):
        if dtype == STR:
            return self.u32(28) + self.u32(dtype) + self.u32(1) + self.u64(count) + self.u64(string_bytes)
        return self.u32(20) + self.u32(dtype) + self.u32(1) + self.u64(count)


def prop(name, value, dtype=None):
    if dtype is None:
        dtype = (BOOL if isinstance(value, bool) else STR if isinstance(value, str) else
                 TS if isinstance(value, datetime.datetime) else F64 if isinstance(value, float) else I32)
    return name, dtype, value


def segment(e, toc, objects, raw_chunks, interleaved_channels=None):
    """objects: list of (path, raw_index_bytes | NO_RAW_DATA | SAME_AS_PREVIOUS, props).
    raw_chunks: bytes of all raw data. Returns the encoded segment."""
    w = Writer(e)
    meta = b''
    if toc & TOC_META:
        meta = w.u32(len(objects))
        for opath, index, props in objects:
            meta += w.string(opath)
            meta += w.u32(index) if isinstance(index, int) else index
            meta += w.u32(len(props))
            for name, dtype, value in props:
                meta += w.string(name) + w.u32(dtype) + w.value(dtype, value)
    if e == '>':
        toc |= TOC_BIG_ENDIAN
    # The ToC mask is always little-endian; the rest of the lead-in follows the segment.
    lead = b'TDSm' + struct.pack('<I', toc) + struct.pack(e + 'IQQ', 4713, len(meta) + len(raw_chunks), len(meta))
    return lead + meta + raw_chunks


def ramp(n, lo, hi):
    return [lo + (hi - lo) * i / max(n - 1, 1) for i in range(n)]


def build():
    """Returns (file bytes, expected) where expected maps channel path -> (dtype, values)."""
    expected = {}
    segments = []

    # ── Segment 1: most groups, little-endian, contiguous ─────────────────────
    w = Writer('<')
    objs, raw = [], b''

    def add_channel(group, name, dtype, vals, props=()):
        nonlocal raw
        p = path(group, name)
        data = w.values(dtype, vals)
        string_bytes = len(data) if dtype == STR else None
        objs.append((p, w.raw_index(dtype, len(vals), string_bytes), list(props)))
        raw += data
        expected[p] = (dtype, list(vals))

    objs.append((path(), NO_RAW_DATA, [
        prop('name', 'TDMSee Test Coverage'),
        prop('author', 'scripts/make_test_tdms.py'),
        prop('description', 'Exercises data types, channel lengths, metadata, groups and segment layouts.'),
        prop('datetime', START),
        prop('Test Revision', 3),
        prop('Contains Unicode', True),
    ]))

    # Numeric types: extremes first, then a ramp, 256 values each.
    g = 'Numeric Types'
    objs.append((path(g), NO_RAW_DATA, [
        prop('description', 'One channel per numeric TDMS type, extremes first.'),
        # One property of every TDMS property type.
        prop('prop int8', -12, I8), prop('prop int16', -1234, I16), prop('prop int32', -123456, I32),
        prop('prop int64', -1234567890123, I64), prop('prop uint8', 250, U8), prop('prop uint16', 65000, U16),
        prop('prop uint32', 4000000000, U32), prop('prop uint64', 2 ** 63 + 5, U64),
        prop('prop float32', 3.25, F32), prop('prop float64', math.pi, F64),
        prop('prop bool', False), prop('prop string', 'plain text'), prop('prop empty string', ''),
        prop('prop timestamp', START),
    ]))
    n = 256
    int_specs = [
        ('int8', I8, -128, 127), ('int16', I16, -32768, 32767),
        ('int32', I32, -2 ** 31, 2 ** 31 - 1), ('int64', I64, -2 ** 63, 2 ** 63 - 1),
        ('uint8', U8, 0, 255), ('uint16', U16, 0, 65535),
        ('uint32', U32, 0, 2 ** 32 - 1), ('uint64', U64, 0, 2 ** 64 - 1),
    ]
    for label, dtype, lo, hi in int_specs:
        extremes = [lo, hi, 0, 1] + ([-1] if lo < 0 else [])
        step = max((hi - lo) // n, 1)
        vals = extremes + [lo + step * i for i in range(n - len(extremes))]
        add_channel(g, label, dtype, vals, [
            prop('unit_string', 'counts'),
            prop('minimum', lo, dtype), prop('maximum', hi, dtype),
            prop('description', f'{label}: minimum, maximum, 0, 1{", -1" if lo < 0 else ""}, then a ramp'),
        ])
    f32 = [1.5, -2.25, 3.4028234663852886e38, 1.1754943508222875e-38] + \
          [struct.unpack('f', struct.pack('f', 10 * math.sin(i / 20)))[0] for i in range(n - 4)]
    add_channel(g, 'float32', F32, f32, [prop('unit_string', 'V')])
    add_channel(g, 'float64', F64, [math.pi, -math.e, 1e300, -1e-300] + [100 * math.cos(i / 30) for i in range(n - 4)],
                [prop('unit_string', 'V')])
    add_channel(g, 'float64 Specials', F64,
                [0.0, -0.0, float('nan'), float('inf'), float('-inf'), 5e-324, 2.2250738585072014e-308, 1.7976931348623157e308],
                [prop('description', 'zero, negative zero, NaN, +Inf, -Inf, smallest subnormal, smallest normal, largest')])

    # Waveforms with timing metadata.
    g = 'Waveforms'
    objs.append((path(g), NO_RAW_DATA, [prop('description', 'Sampled signals with waveform timing properties.')]))
    rate = 100_000.0
    add_channel(g, 'Sine 1 kHz', F64, [0.5 + 2.5 * math.sin(2 * math.pi * 1000 * i / rate) for i in range(10_000)], [
        prop('wf_start_time', START), prop('wf_increment', 1 / rate), prop('wf_start_offset', 0.0),
        prop('wf_samples', 10_000), prop('unit_string', 'V'), prop('NI_ChannelName', 'Sine 1 kHz'),
    ])
    rate = 1000.0
    add_channel(g, 'Square 5 Hz', F32, [1.0 if (i // 100) % 2 == 0 else -1.0 for i in range(2000)], [
        prop('wf_start_time', START), prop('wf_increment', 1 / rate), prop('wf_start_offset', 0.25),
        prop('unit_string', 'A'),
    ])
    add_channel(g, 'Noisy Ramp', F64, [i * 0.01 + 0.05 * math.sin(i * 7.3) for i in range(5000)], [
        prop('SampleRate', 250.0), prop('unit_string', 'mm'),
        prop('description', 'Uses SampleRate instead of wf_increment'),
    ])
    add_channel(g, 'Thermocouple', F64, [22.0 + 3 * math.sin(i / 60) + i * 0.002 for i in range(600)], [
        prop('wf_increment', 1.0), prop('unit_string', '°C'), prop('Sensor', 'Type K'),
    ])

    # Channel lengths, including a channel object with no raw data at all.
    g = 'Channel Lengths'
    objs.append((path(g), NO_RAW_DATA, [prop('description', 'Channels from no data up to 250 000 samples.')]))
    objs.append((path(g, 'No Data'), NO_RAW_DATA, [prop('description', 'Channel object with no raw data index')]))
    expected[path(g, 'No Data')] = (None, [])
    for length in (0, 1, 2, 7, 1000, 250_000):
        add_channel(g, f'Length {length}', F64, [i * 0.5 for i in range(length)],
                    [prop('Expected Length', length)])

    # Strings, booleans and timestamps.
    g = 'Strings, Booleans & Timestamps'
    objs.append((path(g), NO_RAW_DATA, [prop('description', 'Non-numeric channel types.')]))
    labels = ['alpha', 'beta', '', 'héllo wörld', '日本語テキスト', 'quote " and apostrophe \'',
              'comma, semicolon; tab\there', 'line\nbreak', 'x' * 200, 'end']
    add_channel(g, 'Labels', STR, labels * 2, [prop('description', 'Empty, accented, CJK, quotes, tab, newline, 200 chars')])
    add_channel(g, 'Pass/Fail', BOOL, [i % 3 != 0 for i in range(20)])
    add_channel(g, 'Event Time', TS, [START + datetime.timedelta(minutes=i, milliseconds=250 * i) for i in range(20)])
    add_channel(g, 'Status Code', U16, [200, 201, 204, 301, 404, 500, 503] * 2 + [0] * 6)

    # Same-named channels in different groups, with different values.
    for group, serial, vbatt, temp in (('DUT A', 'A-1001', 12.0, 25.0), ('DUT B', 'B-2002', 13.0, 40.0)):
        objs.append((path(group), NO_RAW_DATA, [
            prop('SerialNumber', serial), prop('HarnessID', 'H-07'), prop('StartTime', START),
        ]))
        add_channel(group, 'VBatt', F64, [vbatt + 0.001 * i for i in range(100)], [prop('unit_string', 'V')])
        add_channel(group, 'Temperature', F64, [temp + 0.1 * math.sin(i / 10) for i in range(100)],
                    [prop('unit_string', '°C')])
        add_channel(group, 'Current', F32, [struct.unpack('f', struct.pack('f', (vbatt - 11) * 0.1 + 0.0001 * i))[0]
                                            for i in range(100)], [prop('unit_string', 'A')])

    # Unicode names and apostrophes (escaped as '' inside TDMS paths).
    g = "Operator's Bench Ω"
    objs.append((path(g), NO_RAW_DATA, [prop('Location', 'Lab 3 – Bay 2')]))
    add_channel(g, 'Temp °C', F64, ramp(50, 18.0, 24.0), [prop('unit_string', '°C')])
    add_channel(g, 'Δ Pressure (kPa)', F32, [struct.unpack('f', struct.pack('f', v))[0] for v in ramp(50, -5.0, 5.0)])
    add_channel(g, "Operator's Note", STR, ['ok'] * 49 + ["can't reproduce"])

    # A group that only carries properties.
    objs.append((path('Empty Group'), NO_RAW_DATA, [prop('description', 'Properties only, no channels'),
                                                     prop('Notes', 'Should appear with zero channels, or be hidden')]))

    segments.append(segment('<', TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW, objs, raw))

    # ── Segments 2–4: one group written across several segments ───────────────
    g = 'Multi Segment'
    chunked, counter = path(g, 'Chunked'), path(g, 'Counter')
    late = path(g, 'Late Start')
    expected[chunked] = (F64, [])
    expected[counter] = (I32, [])
    expected[late] = (F64, [])

    def chunk_vals(start, cnt):
        return [math.sin(i / 50) for i in range(start, start + cnt)], list(range(start, start + cnt))

    # Segment 2: new object list, 1 000 samples each.
    c, k = chunk_vals(0, 1000)
    segments.append(segment('<', TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW, [
        (path(g), NO_RAW_DATA, [prop('description', 'Written across four segments')]),
        (chunked, w.raw_index(F64, 1000), [prop('unit_string', 'V')]),
        (counter, w.raw_index(I32, 1000), []),
    ], w.values(F64, c) + w.values(I32, k)))
    expected[chunked][1].extend(c); expected[counter][1].extend(k)

    # Segment 3: raw data only (no metadata) holding two chunks; reuses segment 2's layout.
    raw = b''
    for start in (1000, 2000):
        c, k = chunk_vals(start, 1000)
        raw += w.values(F64, c) + w.values(I32, k)
        expected[chunked][1].extend(c); expected[counter][1].extend(k)
    segments.append(segment('<', TOC_RAW, [], raw))

    # Segment 4: incremental metadata. Chunked keeps its index ("same as previous"),
    # Counter changes to 500 values, and a new channel joins the list.
    c, _ = chunk_vals(3000, 1000)
    _, k = chunk_vals(3000, 500)
    l_vals = [1000 + i for i in range(500)]
    segments.append(segment('<', TOC_META | TOC_RAW, [
        (chunked, SAME_AS_PREVIOUS, []),
        (counter, w.raw_index(I32, 500), []),
        (late, w.raw_index(F64, 500), [prop('description', 'First appears in the fourth segment')]),
    ], w.values(F64, c) + w.values(I32, k) + w.values(F64, [float(v) for v in l_vals])))
    expected[chunked][1].extend(c); expected[counter][1].extend(k); expected[late][1].extend(float(v) for v in l_vals)

    # ── Segment 5: interleaved raw data ───────────────────────────────────────
    g = 'Interleaved'
    n = 2000
    axes = {'X': [math.cos(i / 100) for i in range(n)],
            'Y': [math.sin(i / 100) for i in range(n)],
            'Z': [i / n for i in range(n)]}
    raw = b''.join(struct.pack('<ddd', axes['X'][i], axes['Y'][i], axes['Z'][i]) for i in range(n))
    segments.append(segment('<', TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW | TOC_INTERLEAVED, [
        (path(g), NO_RAW_DATA, [prop('description', 'Samples interleaved X,Y,Z,X,Y,Z,…')]),
    ] + [(path(g, a), w.raw_index(F64, n), [prop('unit_string', 'g')]) for a in axes], raw))
    for a, vals in axes.items():
        expected[path(g, a)] = (F64, vals)

    # ── Segment 6: big-endian ────────────────────────────────────────────────
    g = 'Big Endian'
    be = Writer('>')
    ints = [-500 + 2 * i for i in range(500)]
    floats = [1000.0 / (i + 1) for i in range(500)]
    segments.append(segment('>', TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW, [
        (path(g), NO_RAW_DATA, [prop('description', 'Segment written big-endian')]),
        (path(g, 'Ramp int32'), be.raw_index(I32, 500), [prop('unit_string', 'counts')]),
        (path(g, 'Reciprocal float64'), be.raw_index(F64, 500), []),
    ], be.values(I32, ints) + be.values(F64, floats)))
    expected[path(g, 'Ramp int32')] = (I32, ints)
    expected[path(g, 'Reciprocal float64')] = (F64, floats)

    return b''.join(segments), expected


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else 'testdata/TDMSee Test Coverage.tdms'
    data, expected = build()
    with open(out, 'wb') as f:
        f.write(data)
    groups = sorted({p.split('/')[1] for p in expected})
    print(f'wrote {out}: {len(data):,} bytes, {len(groups)} groups with channels, {len(expected)} channels')
