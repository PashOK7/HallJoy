"""Akko 5075 V5 HE and TMR profiles checked against the official v4 client."""
from pathlib import Path
import hashlib
import json
import re

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / 'docs/research/rongyuan-stream'


def checked_akko5075_profiles():
    akko = json.loads((DATA/'akko-5075-v5-he.json').read_bytes())
    vendor_dir = ROOT/'.local/research/akko-5075v5-20261124/vendor/resources/app/dist/js'
    for name, expected in akko['sources'].items():
        if (vendor_dir/name).is_file():
            assert hashlib.sha256((vendor_dir/name).read_bytes()).hexdigest() == expected, name
    profiles = []
    if vendor_dir.is_dir():
        index = (vendor_dir/'index.14e69e81.js').read_text(encoding='utf8')
        classes = (vendor_dir/'fd425c23.js').read_text(encoding='utf8')
    for entry in akko['boards']:
        variant = entry['variant']
        matrix = akko['matrices'][variant]
        assert len(matrix) == 512 and hashlib.sha256(bytes(matrix)).hexdigest() == entry['matrix_sha256']
        if vendor_dir.is_dir():
            record_prefix = f'{{id:{entry["board"]},vid:{entry["vid"]},pid:{entry["pid"]},'
            record = index[index.index(record_prefix):].split('},{id:', 1)[0]
            assert f'name:"{entry["vendor_name"]}"' in record and 'magnetism:!0' in record
            assert f'case"{entry["vendor_name"]}":return new {entry["vendor_class"]}(a);' in classes
            model_start = f'class {entry["vendor_class"]} extends {entry["parent"]}{{'
            model_matrix = re.search(r'defaultMatrix=(\[[0-9,]+\])', classes[classes.index(model_start):])[1]
            assert json.loads(model_matrix) == matrix
        profiles.append(dict(entry, brand='Akko', model='5075 V5 HE', product=f'RY1B-{entry["board"]}',
                             matrix=matrix, range_um=3300, precision_enum=True, evidence='akko-5075-v5-he.json'))
    # Native Rust-only US TMR. The four non-switch slots differ from HE.
    matrix = akko['matrices']['ANSI'].copy()
    for slot in (90, 96):
        pos = slot * 4
        matrix[pos:pos+8] = matrix[pos+4:pos+8] + matrix[pos:pos+4]
    assert hashlib.sha256(bytes(matrix)).hexdigest() == '87523d10b368333a203df8c6cc89ea1ed2f035812e04e772c0a6050d759eb499'
    if vendor_dir.is_dir():
        record = index.split('{id:3800,vid:12625,pid:20528,', 1)[1].split('},{id:', 1)[0]
        name = 'ry5088_akko_5075_us_tmr_3m_8k_8k_ry1049es'
        assert f'name:"{name}"' in record and 'keyLayout:m.Common82_SG9000' in record
        assert 'max:3.4,step:.005' in record and f'case"{name}":return new J8(a);' in classes
        model = classes.split('class J8 extends i{', 1)[1].split('class ', 1)[0]
        assert json.loads(re.search(r'defaultMatrix=(\[[0-9,]+\])', model)[1]) == matrix
        assert 'class i extends t{' in classes and 'from"./242cebcf.js"' in classes
        assert 'n>=768&&n<1280?100:n>=1280?200:10' in (vendor_dir/'242cebcf.js').read_text(encoding='utf8')
    channels = [item[2] if item[:2] == [0,0] and item[3] == 0 else
                0x409 if item == [10,1,0,0] else 0
                for item in (matrix[i:i+4] for i in range(0,512,4))]
    source = (ROOT/'src/HallJoyRust/src/rongyuan.rs').read_text(encoding='utf8')
    columns = source.split('static AKKO_TMR: WiredProfile', 1)[1].split('let columns = ',1)[1].split(';',1)[0]
    import ast
    slots = [key for column in ast.literal_eval(columns) for key in column]
    assert len(slots) == 90 and slots + [0]*38 == channels
    assert len(set(channels) - {0}) == 82
    profiles.append(dict(board=3800, vid=0x38ee, pid=1, brand='Akko', model='5075 V5 TMR',
                         product='RY1B-3800', matrix=matrix, range_um=3400,
                         precision_enum=False, evidence='akko-5075-v5-tmr-rust'))
    return profiles
