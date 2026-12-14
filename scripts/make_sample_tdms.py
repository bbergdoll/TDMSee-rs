#!/usr/bin/env python3
"""Generate testdata/Sample TDMS File.tdms, an ordinary-looking log to open and browse.

    python3 scripts/make_sample_tdms.py ["testdata/Sample TDMS File.tdms"]

Two invented weather stations with a few waveforms, single readings and text
channels, all in one segment. Every name and value is made up; do not replace the
file with a recording from real equipment, because this repository is public.
No third-party packages. Floating-point values come from the platform's libm, so a
file regenerated on another OS can differ in the last bit.
"""
import datetime
import math
import random
import sys

from make_test_tdms import (F32, F64, NO_RAW_DATA, STR, TOC_META, TOC_NEW_OBJ_LIST, TOC_RAW, U8,
                            Writer, path, prop, segment)

START = datetime.datetime(2026, 1, 1, tzinfo=datetime.timezone.utc)
MINUTES = 30 * 24 * 60  # 30 days, one sample a minute


def build():
    rng = random.Random(1)
    w = Writer('<')
    objs, raw = [], []

    def add(group, name, dtype, vals, unit='', increment=None, description=''):
        data = w.values(dtype, vals)
        props = [prop('unit_string', unit), prop('description', description)]
        if increment is not None:
            props += [prop('wf_start_time', START), prop('wf_start_offset', 0.0),
                      prop('wf_increment', increment), prop('wf_samples', len(vals))]
        objs.append((path(group, name), w.raw_index(dtype, len(vals), len(data) if dtype == STR else None), props))
        raw.append(data)

    objs.append((path(), NO_RAW_DATA, [
        prop('name', 'Sample TDMS File'),
        prop('author', 'scripts/make_sample_tdms.py'),
        prop('description', 'Made-up weather data for trying out TDMSee.'),
        prop('datetime', START),
    ]))

    for group, altitude, mean in (('North Station', 420.0, 4.0), ('South Station', 35.0, 11.0)):
        objs.append((path(group), NO_RAW_DATA, [
            prop('description', 'Invented station; not real measurements.'),
            prop('Altitude', altitude),
        ]))
        day = [2 * math.pi * i / 1440 for i in range(MINUTES)]
        drift = [3 * math.sin(d / 9) for d in day]
        temp = [mean + s - 5 * math.cos(d) + rng.uniform(-0.2, 0.2) for d, s in zip(day, drift)]
        add(group, 'Air Temperature', F64, temp, '°C', 60.0)
        add(group, 'Humidity', F64, [min(100.0, max(0.0, 70 - 2.5 * (t - mean) + rng.uniform(-1, 1))) for t in temp],
            '%', 60.0)
        add(group, 'Pressure', F64, [1013.25 - altitude * 0.12 - 2 * s + rng.uniform(-0.1, 0.1) for s in drift],
            'hPa', 60.0)
        add(group, 'Solar Irradiance', F32, [max(0.0, -600 * math.cos(d)) for d in day], 'W/m²', 60.0)
        add(group, 'Wind Speed', F32, [abs(4 + 2 * math.sin(d / 3) + rng.uniform(-1.5, 1.5)) for d in day],
            'm/s', 60.0)
        add(group, 'Rain Detected', U8, [int(math.sin(d / 5) > 0.8) for d in day], '', 60.0)
        add(group, 'Mast Vibration', F64,
            [math.exp(-i / 20_000) * math.sin(2 * math.pi * 12 * i / 2000) + rng.uniform(-0.02, 0.02)
             for i in range(50_000)], 'g', 1 / 2000, 'Short burst at 2 kHz')
        add(group, 'Battery Voltage', F64, [3.7], 'V', description='One reading')
        add(group, 'Notes', STR, ['Station started', 'Rain gauge cleaned', 'Log closed'])

    return segment('<', TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW, objs, b''.join(raw))


if __name__ == '__main__':
    out = sys.argv[1] if len(sys.argv) > 1 else 'testdata/Sample TDMS File.tdms'
    data = build()
    with open(out, 'wb') as f:
        f.write(data)
    print(f'wrote {out}: {len(data):,} bytes')
