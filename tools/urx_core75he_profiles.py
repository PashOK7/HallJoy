"""Validate the three URX Core 75HE wired profiles against their reviewed extraction."""
from pathlib import Path
import hashlib
import json
import re

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "docs/research/rongyuan-stream"


def checked_urx_core75he():
    evidence_path = DATA / 'urx-core75he.json'
    evidence = json.loads(evidence_path.read_bytes())
    report = json.loads((DATA / 'urx_core75he_ansi.json').read_bytes())
    source = ROOT / evidence['source']['path']
    raw = source.read_bytes() if source.is_file() else None
    if raw is not None:
        assert hashlib.sha256(raw).hexdigest() == evidence['source']['sha256']
        text = raw.decode('utf-8')
        geometry = re.search(r'\brF=(\[\{code:"Escape",value:41,[^\]]+\])', text)[1]
        assert hashlib.sha256(geometry.encode()).hexdigest() == evidence['layout']['geometry_sha256']
        assert 'e==="common81_beat75_v2"?rF:' in text
        assert 'class Fo extends Et{' in text and 'class Et extends tx{' in text
        assert '"FEA_CMD_SET_MAGNETISM_REPOR",27' in text and '"FEA_CMD_GET_FEATURE_LIST",230' in text
        assert '"REPORT_ID",5);d(this,"REPORT_COUNT",31)' in text
    keys = {key['hid'] for key in report['keys'] if not key.get('displayOnly')}
    assert len(keys) == evidence['layout']['physical_keys'] == 80
    assert sum(bool(key.get('displayOnly')) for key in report['keys']) == 1
    entries = []
    for row in evidence['boards']:
        board, vid, pid = (row[key] for key in ('board', 'vid', 'pid'))
        assert (vid, pid) == (0x39ab, 0x9016)
        matrix = evidence['matrices'][row['vendorClass']]
        assert len(matrix) == 512 and hashlib.sha256(bytes(matrix)).hexdigest() == row['matrixSha256']
        codes = []
        for pos in range(0, 512, 4):
            a, b, c, d = matrix[pos:pos+4]
            if not (a or b or d) and c: codes.append(c)
            if (a, b) == (10, 1): codes.append(0x409)
        assert len(codes) == len(keys) and set(codes) == keys
        if raw is not None:
            prefix = f'{{id:{board},vid:{vid},pid:{pid},layoutName:"common81_beat75_v2",name:"'
            assert prefix + row['vendorName'] + '",displayName:"Core 75HE",company:"URX(R)"' in text
            cls = re.escape(row['vendorClass'])
            pattern = rf'class {cls} extends Fo\{{constructor\(\)\{{super\(\.\.\.arguments\);d\(this,"defaultMatrix",(\[[0-9,]+\])'
            assert json.loads(re.search(pattern, text)[1]) == matrix
            assert f'{row["vendorName"]}:{row["vendorClass"]}}}' in text
        entries.append(dict(board=board, vid=vid, pid=pid, brand='URX', model='Core 75HE',
                            range_um=3300, precision_enum=True, matrix=matrix,
                            product=f'RY1B-{board}', evidence='urx-core75he.json'))
    assert [m['board'] for m in entries] == [4175, 4248, 4325]
    assert report['identity']['products'] == [m['product'] for m in entries]
    return entries
