"""Four Akko 5075 V5 HE wired profiles derived from the official v4 client."""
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
    return profiles
