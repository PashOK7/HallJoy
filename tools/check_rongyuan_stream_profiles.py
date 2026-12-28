"""Audit exact stream profiles against pinned vendor matrices and runtime rows."""
from pathlib import Path
import hashlib
import json
import re
ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / 'docs/research/rongyuan-stream'
for filename, digest in json.loads((DATA/'source-lock.json').read_bytes()).items():
    assert hashlib.sha256((DATA/filename).read_bytes()).hexdigest()==digest, filename
profiles = json.loads((DATA / 'profiles.json').read_bytes())
profiles.append(json.loads((DATA / 'fun60-max-2306.json').read_bytes())['profile'])
fun87 = json.loads((DATA / 'fun87-he-4088.json').read_bytes())
profiles.append(fun87['profile'])
from keydous_nj98v4s import checked_profile
profiles.append(checked_profile())
records = json.loads((DATA / 'admission_sources.json').read_bytes())['records']
header = (ROOT / 'src/HallJoyProject/HallJoy/rongyuan_stream_protocol.h').read_text(encoding='utf8')
def header_row(m, matrix):
    return ('{'+','.join(str(m[k]) for k in ('board','vid','pid'))+',L"'+m['brand']+' '+m['model']+'","'+m['product']+'",'
            +str(m['range_um'])+','+str(m['precision_enum']).lower()+',{{'+','.join(map(str,matrix))+'}}}')
def check_app_evidence(m, key):
    """Profiles admitted from the official MonsGeek web driver (RY5088 class chunk) rather
    than a per-class manufacturer chunk. The chunk and its stream parent k are the ones
    reviewed in usb-identity-audit/approved-aliases.json; stock firmware fragments are
    re-checked whenever the local image is present (tools/extract_monsgeek_fun60_ultra_2352.py)."""
    evidence = json.loads((DATA/m['evidence']).read_bytes())
    entry = next(e for e in evidence['models'] if (e['board'], e['vid'], e['pid']) == key)
    assert (entry['brand'], entry['model'], entry['product']) == (m['brand'], m['model'], m['product'])
    assert m['product'] == f"RY1B-{m['board']}" and not m['precision_enum'] and 'parent' not in m
    assert entry['source_record']['record'].startswith(f"{{id:{m['board']},vid:{m['vid']},pid:{m['pid']},")
    assert 'magnetism:!0' in entry['source_record']['record']
    model = entry['model_class']
    assert re.fullmatch(r'class \w+ extends k\{\}', re.sub(r'default\w*Matrix=\[[0-9,]+\];?', '', model)), key
    matrix = json.loads(re.search(r'defaultMatrix=(\[[0-9,]+\])', model)[1])
    assert len(matrix) == 512 and matrix == m['matrix'], key
    assert hashlib.sha256(bytes(matrix)).hexdigest() == entry['matrix_sha256']
    aliases = json.loads((ROOT/'docs/research/usb-identity-audit/approved-aliases.json').read_bytes())
    assert 'class k extends t{' in aliases['parent_class']
    assert any(a.get('model_source', {}).get('sha256') == entry['model_source']['sha256'] for a in aliases['aliases']), key
    chunk = ROOT/entry['model_source']['source']
    if chunk.exists():
        raw = chunk.read_bytes()
        assert hashlib.sha256(raw).hexdigest() == entry['model_source']['sha256'] and model.encode() in raw, key
    firmware = ROOT/entry['firmware_local']
    if firmware.exists():
        raw = firmware.read_bytes()
        assert hashlib.sha256(raw).hexdigest() == entry['firmware_sha256'], key
        for field in ('enable', 'producer', 'sender'):
            fragment = bytes.fromhex(entry[field+'_hex'])
            assert raw[entry[field+'_offset']:entry[field+'_offset']+len(fragment)] == fragment, (key, field)
    assert header_row(m, matrix) in header, key
def check_client_evidence(m, key):
    """Profiles admitted from the RongYuan CN desktop client class chain
    (tools/extract_rongyuan_irok_mars68pro_2438.py): a data-only Babel class on the stream
    parent Epa, the parent of the tester-confirmed FUN60 Ultra TMR 2352 client class. The
    client source is re-checked whenever the local copy is present."""
    evidence = json.loads((DATA/m['evidence']).read_bytes())
    entry = next(e for e in evidence['models'] if (e['board'], e['vid'], e['pid']) == key)
    assert (entry['brand'], entry['model'], entry['product']) == (m['brand'], m['model'], m['product'])
    assert m['product'] == f"RY1B-{m['board']}" and not m['precision_enum'] and 'parent' not in m
    for record in (entry['source_record']['record'], entry['iot_record']['record']):
        assert record.startswith(f"{{id:{m['board']},vid:{m['vid']},pid:{m['pid']},") and 'magnetism:!0' in record, key
    assert entry['model_source']['parent'] == 'Epa' and entry['model_source']['reference'].endswith('-> Epa')
    model = entry['model_class']
    assert model.startswith('var ') and model.endswith('}(Epa)') and 'var t,r,a,n=' in model, key
    assert set(re.findall(r'"(default\w*Matrix)"', model)) == {'defaultMatrix', 'defaultFnMatrix'}, key
    assert len(m['matrix']) == 512 and entry['matrix'] == m['matrix'], key
    assert hashlib.sha256(bytes(m['matrix'])).hexdigest() == entry['matrix_sha256']
    source = ROOT/entry['model_source']['source']
    if source.exists():
        raw = source.read_bytes()
        assert hashlib.sha256(raw).hexdigest() == entry['model_source']['sha256'] and model.encode() in raw, key
    assert header_row(m, m['matrix']) in header, key
from akko_5075_v5_profiles import checked_akko5075_profiles
profiles.extend(checked_akko5075_profiles())
akko_v3 = json.loads((DATA/'akko-5075-v3-he.json').read_bytes())
akko_v3_matrix = json.loads((DATA/'akko-5075-v5-he.json').read_bytes())['matrices']['ANSI']
assert (akko_v3['board'], akko_v3['vid'], akko_v3['pid']) == (2807, 0x3151, 0x502f)
assert hashlib.sha256(bytes(akko_v3_matrix)).hexdigest() == akko_v3['matrix_sha256']
akko_vendor = ROOT / '.local/research/akko-5075v5-20261124/vendor/resources/app/dist/js'
if akko_vendor.is_dir():
    for name, digest in akko_v3['sources'].items():
        assert hashlib.sha256((akko_vendor/name).read_bytes()).hexdigest() == digest, name
    index = (akko_vendor/'index.14e69e81.js').read_text(encoding='utf-8')
    classes = (akko_vendor/'fd425c23.js').read_text(encoding='utf-8')
    record = index.split('{id:2807,vid:12625,pid:20527,', 1)[1].split('},{id:', 1)[0]
    assert f'name:"{akko_v3["vendor_name"]}"' in record and 'keyLayout:m.Common82_SG9000' in record
    assert f'case"{akko_v3["vendor_name"]}":return new e5(a);' in classes
    matrix = re.search(r'class e5 extends i\{defaultMatrix=(\[[0-9,]+\])', classes)[1]
    assert json.loads(matrix) == akko_v3_matrix
profiles.append(dict(akko_v3, matrix=akko_v3_matrix, evidence='akko-5075-v3-he.json'))
m1_uk = json.loads((DATA/'monsgeek-m1-v5-tmr-2536.json').read_bytes())
assert (m1_uk['board'], m1_uk['vid'], m1_uk['pid']) == (2536, 0x3151, 0x5030)
assert hashlib.sha256(bytes(m1_uk['matrix'])).hexdigest() == m1_uk['matrix_sha256']
assert m1_uk['matrix'][40:44] == [0, 0, 100, 0] and m1_uk['matrix'][300:304] == [0, 0, 50, 0]
assert hashlib.sha256((DATA/'monsgeek_m1_v5_tmr_uk_iso.json').read_bytes()).hexdigest() == m1_uk['report_sha256']
m1_vendor = ROOT / '.local/research/monsgeek-20260922'
if all((m1_vendor/name).is_file() for name in m1_uk['sources']):
    for name, digest in m1_uk['sources'].items():
        assert hashlib.sha256((m1_vendor/name).read_bytes()).hexdigest() == digest, name
    index = (m1_vendor/'index.13c08899.js').read_text(encoding='utf-8')
    classes = (m1_vendor/'a0c3a7d8.js').read_text(encoding='utf-8')
    record = index.split('{id:2536,vid:12625,pid:20528,', 1)[1].split('},{id:', 1)[0]
    assert f'name:"{m1_uk["vendor_name"]}"' in record and 'Common82_M1_V5_UK' in record
    assert f'case"{m1_uk["vendor_name"]}":return new d8(a);' in classes
    matrix = re.search(r'class d8 extends k\{defaultMatrix=(\[[0-9,]+\])', classes)[1]
    assert json.loads(matrix) == m1_uk['matrix']
profiles.append(dict(m1_uk, evidence='monsgeek-m1-v5-tmr-2536.json'))
m1_family_file = 'monsgeek-m1-v5-tmr-family.json'
m1_family = json.loads((DATA/m1_family_file).read_bytes())
local_sources = {}
for path, digest in m1_family['sources'].items():
    source = ROOT/path
    if source.is_file():
        raw = source.read_bytes()
        assert hashlib.sha256(raw).hexdigest() == digest, path
        local_sources[source.name] = raw.decode('utf-8')

family = m1_family['models']
assert [m['board'] for m in family] == [2247, 2536, 2679, 2949, 4158, 4211, 4212]
for name in ('index.13c08899.js', 'index.dc20bdb4.js'):
    if name not in local_sources:
        continue
    index = local_sources[name]
    rows = re.split(r'(?=\{id:\d+,vid:\d+,pid:\d+,)', index)[1:]
    retail = [row for row in rows if re.search(r'displayName:"M1 V5 TMR(?: ISO)?"', row)]
    assert len(retail) == len(family), name
    for m in family:
        fields = ','.join(f'{key}:{m[field]}' for key,field in [('id','board'),('vid','vid'),('pid','pid')])
        record = next(row for row in retail if row.startswith('{' + fields + ','))
        assert f'name:"{m["vendor_name"]}"' in record and f'.{m["vendor_layout"]},' in record
        assert 'company:"MonsGeek"' in record and 'magnetism:!0' in record
for m in family:
    board = m['board']
    matrix = list(bytes.fromhex(m['matrix_hex']))
    assert len(matrix) == 512 and hashlib.sha256(bytes(matrix)).hexdigest() == m['matrix_sha256']
    iso = m['vendor_layout'] in ('Common82_M1_V5_UK', 'Common82_M1_V5_ISO')
    assert iso == (board in (2536, 4158, 4211))
    assert matrix[42] == (100 if iso else 0) and matrix[302] == (50 if iso else 0)
    classes = local_sources.get('a0c3a7d8.js')
    if classes:
        assert 'class k extends t{' in classes and 'from"./26f7a06d.js"' in classes
        assert f'case"{m["vendor_name"]}":return new {m["vendor_class"]}(a);' in classes
        prefix = f'class {m["vendor_class"]} extends {m["parent"]}{{defaultMatrix='
        assert json.loads(classes.split(prefix, 1)[1].split(']', 1)[0] + ']') == matrix
    assert header_row(m, matrix) in header
    if board not in (2536, 2949):
        profiles.append(dict(m, matrix=matrix, evidence=m1_family_file))
assert {int(board) for board in re.findall(r'RY1B-(\d+)",4000,false,\{\{', '\n'.join(
    line for line in header.splitlines() if 'L"MonsGeek M1 V5 TMR"' in line
))} == {m['board'] for m in family}

fun60_he_file = 'fun60-ultra-he.json'
fun60_he = json.loads((DATA / fun60_he_file).read_bytes())
he_matrix = fun60_he['matrix']
assert len(he_matrix) == 512 and hashlib.sha256(bytes(he_matrix)).hexdigest() == fun60_he['matrix_sha256']
assert [(m['board'], m['vid'], m['pid']) for m in fun60_he['models']] == [(2381, 0x3151, 0x502d), (2387, 0x3151, 0x5030)]
assert he_matrix[4 * 59:4 * 60] == [0, 0, 0, 0]
assert [he_matrix[4 * slot:4 * slot + 4] for slot in (65, 71, 77, 83)] == [
    [0, 0, 230, 0], [10, 1, 0, 0], [0, 0, 101, 0], [0, 0, 228, 0]]
layout_bytes = (ROOT / fun60_he['layout']).read_bytes()
assert hashlib.sha256(layout_bytes).hexdigest() == fun60_he['layout_sha256']
he_layout = json.loads(layout_bytes)
assert he_layout['identity']['products'] == [m['product'] for m in fun60_he['models']]
hid_set = {0x409 if entry == [10, 1, 0, 0] else entry[2]
           for entry in (he_matrix[i:i + 4] for i in range(0, 512, 4))
           if any(entry)}
assert len(hid_set) == 61 and hid_set == {k['hid'] for k in he_layout['keys']}
for path, digest in fun60_he['sources'].items():
    source = ROOT / path
    if source.is_file():
        assert hashlib.sha256(source.read_bytes()).hexdigest() == digest, path
for model in fun60_he['models']:
    firmware = ROOT / model['firmware']
    if firmware.is_file():
        assert hashlib.sha256(firmware.read_bytes()).hexdigest() == model['firmware_sha256'], firmware
    profiles.append(dict(model, matrix=he_matrix, evidence=fun60_he_file))
assert (ROOT / fun60_he['review']).is_file()


gamakay_file = 'gamakay-tk75-tmr-4226.json'
gamakay = json.loads((DATA / gamakay_file).read_bytes())
assert (gamakay['board'], gamakay['vid'], gamakay['pid']) == (4226, 0x3151, 0x5030)
gamakay_ansi = next(m for m in profiles if m['board'] == gamakay['shared_geometry_of'])
matrix = gamakay_ansi['matrix']
assert len(matrix) == 512 and hashlib.sha256(bytes(matrix)).hexdigest() == gamakay['matrix_sha256']
assert gamakay_ansi['product'] == gamakay['product'] and gamakay['range_um'] == 3300
gamakay_sources = {}
for path, digest in gamakay['sources'].items():
    source = ROOT / path
    if source.is_file():
        raw = source.read_bytes()
        assert hashlib.sha256(raw).hexdigest() == digest, path
        gamakay_sources[source.name] = raw.decode('utf-8')
if index := gamakay_sources.get('index.0406f2f2.js'):
    retail = index.split('{id:4226,vid:12625,pid:20528,', 1)[1].split('},{id:', 1)[0]
    assert f'name:"{gamakay["vendor_name"]}"' in retail and f'.{gamakay["vendor_layout"]},' in retail
    assert 'magnetism:!0' in retail and 'max:3.3,step:.01' in retail
    assert re.search(r'case u.Common81_DK82US:case u.Common81_DK82US_v2:case u.Common82_JK_TK75_US_A:return', index)
if loader := gamakay_sources.get('adc55c07.js'):
    assert f'{gamakay["vendor_name"]}:()=>t(()=>import("./ef7e0582.js")' in loader
for name in ('ef7e0582.js', '19feb1a8.js'):
    if source := gamakay_sources.get(name):
        assert 'from"./e28fba1a.js"' in source
        body = re.sub(r'default\w*Matrix=\[[0-9,]+\];?', '', source)
        assert re.search(r'class \w+ extends t\{\}export', body)
        assert json.loads(re.search(r'defaultMatrix=(\[[0-9,]+\])', source)[1]) == matrix
if parent := gamakay_sources.get('e28fba1a.js'):
    assert 'FEA_CMD_SET_MAGNETISM_REPOR=27' in parent and 'FEA_CMD_GET_FEATURE_LIST=230' in parent
profiles.append(dict(gamakay, matrix=matrix, evidence=gamakay_file))

ronin_file = 'evofox-ronin-hs65.json'
ronin = json.loads((DATA / ronin_file).read_bytes())
original = next(m for m in profiles if m['board'] == 3669)
assert (ronin['board'], ronin['vid'], ronin['pid']) == (3934, 0x3151, 0x5029)
assert (ronin['shared_geometry_of'], ronin['range_um'], original['range_um']) == (3669, 3300, 4000)
matrix = original['matrix']
assert hashlib.sha256(bytes(matrix)).hexdigest() == ronin['matrix_sha256']
report = json.loads((DATA / 'evofox_ronin_hs65_ansi.json').read_bytes())
assert report['identity']['products'] == [original['product'], ronin['product']]
assert matrix[40:44] == [0, 0, 100, 0] and matrix[260:264] == [10, 1, 0, 0]
ansi = {matrix[i+2] for i in range(0,512,4) if i != 40 and matrix[i:i+2] == [0,0] and matrix[i+2]}
assert len(ansi) == 65 and ansi | {0x409} == {x['hid'] for x in report['keys']}
for path, digest in ronin['sources'].items():
    source = ROOT / path
    if not source.is_file():
        continue
    raw = source.read_bytes()
    assert hashlib.sha256(raw).hexdigest() == digest, path
    text = raw.decode('utf8')
    if source.name.startswith('index.'):
        for board in (3669,3934):
            record = text.split(f'{{id:{board},vid:12625,pid:20521,',1)[1].split('},{id:',1)[0]
            assert f'name:"{ronin["vendor_name"]}"' in record and f'.{ronin["vendor_layout"]},' in record
            assert 'magnetism:!0' in record and ('max:3.3,step:.005' in record) == (board == 3934)
    elif source.name == 'bb1428d2.js':
        assert 'ry5088_sg_9006_b_1m_8k:()=>t(()=>import("./9bf789a5.js")' in text
    elif source.name == '9bf789a5.js':
        assert 'from"./e5cc7338.js"' in text
        assert json.loads(re.search(r'defaultMatrix=(\[[0-9,]+\])', text)[1]) == matrix
    elif source.name == 'e5cc7338.js':
        assert 'FEA_CMD_SET_MAGNETISM_REPOR=27' in text and 'FEA_CMD_GET_FEATURE_LIST=230' in text
    elif source.name == 'b189a34a.js':
        assert text.count('type:"key"') == 66 and text.count('type:"knob"') == 3
profiles.append(dict(ronin, matrix=matrix, evidence=ronin_file))

from urx_core75he_profiles import checked_urx_core75he
profiles.extend(checked_urx_core75he())

# CHERRY uses the same USB product for two physical matrices.
# Digests were derived from the two MagCrate v321 board definitions,
# masking absent slots (10/75 on ANSI, 80 on ISO) and mapping Fn to 0x409.
# Compare the actual 128 native slots, not the C++ reference catalog.
def checked_mx82():
    import ast

    native = (ROOT / 'src/HallJoyRust/src/rongyuan.rs').read_text(encoding='utf8')
    assert 'MX82_USB: (u16, u16) = (0x046a, 0x012d)' in native
    assert 'matches!(id, (2494 | 3098, 0x046a, 0x012d))' in native
    assert 'board == 2494 { &CHERRY_ANSI } else { &CHERRY_DE }' in native
    factory = native.split('const fn mx82(iso: bool)', 1)[1].split('static CHERRY_ANSI', 1)[0]
    assert 'board: if iso { 3098 } else { 2494 }' in factory and 'range_um: 3000' in factory
    assert 'layout: Some(if iso { MX82_ISO } else { MX82_ANSI })' in factory
    source = factory.split('let columns = ', 1)[1].split(';', 1)[0]
    for board, label, expected in (
        (2494, 'ANSI', '085f9ac07d1a16f95a5dcbf62c2d99e09c97ce0043d445d76d008583afe52790'),
        (3098, 'ISO-DE', '3ceff8be5bd0480119421e96757e1e367c1343d72ff321db9004f73945dcf548'),
    ):
        assert f'"CHERRY MX 8.2 Pro TMR Wireless {label}"' in native
        columns = ast.literal_eval(re.sub(
            r'if iso [{] ([0-9]+) [}] else [{] ([0-9]+) [}]',
            lambda m: m[1 if board == 3098 else 2], source))
        assert len(columns) == 17 and all(len(column) == 6 for column in columns)
        keys = [key for column in columns for key in column] + [0] * 26
        packed = b''.join(key.to_bytes(2, 'little') for key in keys)
        assert hashlib.sha256(packed).hexdigest() == expected, board
        yield dict(board=board, brand='CHERRY XTRFY', model='MX 8.2 Pro TMR Wireless',
                   vid=0x046a, pid=0x012d, evidence='cherry-mx82-rust')


profiles.extend(checked_mx82())
seen = set()
for m in profiles:
    key = (m['board'], m['vid'], m['pid'])
    assert key not in seen
    seen.add(key)
    if m.get('evidence') == 'cherry-mx82-rust':
        assert key in ((2494, 0x046a, 0x012d), (3098, 0x046a, 0x012d))
        continue
    if m.get('evidence') == 'akko-5075-v5-tmr-rust':
        assert key == (3800, 0x38ee, 1)
        native = (ROOT/'src/HallJoyRust/src/rongyuan.rs').read_text(encoding='utf8')
        assert 'AKKO_TMR_ID: WiredIdentity = (3800, 0x38ee, 1)' in native
        assert 'AKKO_TMR_PRESET: &str = "Akko 5075 V5 TMR ANSI"' in native
        assert 'range_um: 3400,' in native and 'precision_enum: false,' in native
        continue
    if m.get('evidence') in ('keydous-nj98v4s.json', 'akko-5075-v3-he.json', 'akko-5075-v5-he.json', 'urx-core75he.json', 'monsgeek-m1-v5-tmr-2536.json', m1_family_file, fun60_he_file, gamakay_file, ronin_file):
        assert header_row(m, m['matrix']) in header, key
        continue
    if m.get('evidence') == 'fun87-he-4088.json':
        assert key == (4088, 0x38ee, 1) and len(m['matrix']) == 512
        assert hashlib.sha256(bytes(m['matrix'])).hexdigest() == fun87['matrix_sha256']
        assert m['matrix'][78 * 4:79 * 4] == [3, 0, 146, 1]
        for path, expected in fun87['local_source_sha256'].items():
            asset = ROOT / path
            if asset.is_file():
                assert hashlib.sha256(asset.read_bytes()).hexdigest() == expected, path
        assert (ROOT / fun87['review']).is_file() and header_row(m, m['matrix']) in header, key
        continue
    if m.get('evidence') == 'fun60-max-2306.json':
        evidence = json.loads((DATA / m['evidence']).read_bytes())
        assert key == tuple(evidence[field] for field in ('board', 'vid', 'pid')) == (2306, 0x3151, 0x5030)
        matrix = m['matrix']
        assert len(matrix) == 512 and hashlib.sha256(bytes(matrix)).hexdigest() == evidence['matrix_sha256']
        for field in ('driver', 'firmware'):
            asset = ROOT / evidence[field]
            if asset.is_file():
                assert hashlib.sha256(asset.read_bytes()).hexdigest() == evidence[field + '_sha256']
        assert (ROOT / evidence['review']).is_file()
        assert header_row(m, matrix) in header, key
        continue
    if m.get('evidence') == 'rongyuan-client-models.json':
        check_client_evidence(m, key)
        continue
    if 'evidence' in m:
        check_app_evidence(m, key)
        continue
    source = (DATA / m['source']).read_bytes()
    assert hashlib.sha256(source).hexdigest() == m['sha256']
    text = source.decode('utf8')
    # Resolve only literal arrays or a local literal constant, never execute vendor JS.
    field = re.search(r'defaultMatrix=(\[[0-9,]+\]|[A-Za-z_$][\w$]*)', text).group(1)
    if not field.startswith('['):
        field = re.search(r'(?:const |,)' + re.escape(field) + r'=(\[[0-9,]+\])', text).group(1)
    matrix = json.loads(field)
    # Class-field arrow functions can override protocol behavior too. Accept only
    # factory map data and reviewed lighting constants; require review for anything else.
    body = text.split('extends ', 1)[1].split('{', 1)[1].rsplit('}export', 1)[0]
    body = re.sub(r'default\w*matrix=(?:\[[0-9,]+\]|[A-Za-z_$][\w$]*);?', '', body, flags=re.I)
    body = re.sub(r'(?:DAZZLE|NORMAL)=\d+;?', '', body)
    body = re.sub(r'COMMONCOLOR=\{[0-9:,]+\};?', '', body)
    # Reviewed Titan SKU renderer: only a switch returning literal colorway labels.
    # This must not whitelist arbitrary arrow functions or protocol overrides.
    sku_labels = r'skuCount=\d+;skuToText=(\w+)=>\{switch\(\1\)\{(?:case \d+:return"[^"\\]*";)*default:return"[^"\\]*"\}\};?'
    reviewed = json.loads((DATA/'reviewed-overrides.json').read_bytes()).get(m['source'], {})
    exact_review = reviewed.get('sha256') == hashlib.sha256(source).hexdigest() and reviewed.get('parent') == m.get('parent')
    assert not body.strip() or re.fullmatch(sku_labels, body) or exact_review, (key, 'unreviewed class behavior', body[:80])
    assert len(matrix) == 512 and matrix == m['matrix'], key
    parent = '60ee4367.js' if m['precision_enum'] else '3dd2d1f8.js' if m['brand'] in ('Akko', 'MonsGeek') else '7a5b12c9.js'
    parent = m.get('parent', parent)
    assert parent in ('7a5b12c9.js', '3dd2d1f8.js', '60ee4367.js', '4796d290.js', '631ebd97.js', '3f643f35.js', '9b8d4f8a.js')
    # Reviewed RK auxiliary-read and updater-only subclasses.
    # Exact sources are locked; they inherit all analog commands unchanged.
    if parent in ('4796d290.js', '631ebd97.js', '3f643f35.js', '9b8d4f8a.js'):
        assert 'from"./7a5b12c9.js"' in (DATA / parent).read_text(encoding='utf8')
    assert m['precision_enum'] == (parent == '60ee4367.js')
    assert text.startswith('import{R as ' if parent=='3dd2d1f8.js' else 'import{C as ') and ('from"./'+parent+'"') in text[:90], key
    record = next(r for r in records if (r['id'], r['vid'], r['pid']) == key)
    assert any(r['chunk'] == m['source'] for r in record['loader_matches'])
    assert 'magnetism:!0' in record['record_literal'], key
    # Compare every compiled matrix byte and admission field, not only WASD.
    start = '{'+','.join(str(m[k]) for k in ('board','vid','pid'))+',L"'+m['brand']+' '+m['model']+'","'+m['product']+'",'+str(m['range_um'])+','+str(m['precision_enum']).lower()+',{{'
    expected = start+','.join(map(str,matrix))+'}}}'
    assert expected in header, key
catalog = json.loads((ROOT/'docs/development/keyboard_support_notices.json').read_bytes())
group = next(g for g in catalog['groups'] if g['id']=='RongYuanStream')
confirmed=group.get('confirmed_devices',[])
retained_trials=group.get('retained_trial_devices',[])
# Native presets use VID, PID and the board number instead of a legacy product hash.
mx82_ids = {(m['board'], m['vid'], m['pid']) for m in profiles
            if m.get('evidence') == 'cherry-mx82-rust'}
assert {(m['board'], m.get('vid'), m['pid']) for m in confirmed
        if (m['brand'], m['model']) == ('CHERRY XTRFY', 'MX 8.2 Pro TMR Wireless')} == mx82_ids
# A confirmed device may name an approved alias tuple: the yellow notice compares the
# USB PID the keyboard actually reports, which is the alias PID for such a revision.
aliases={(a['board'],a['vid'],a['pid']):a
         for a in json.loads((ROOT/'docs/research/usb-identity-audit/approved-aliases.json').read_bytes())['aliases']}
for device in confirmed + retained_trials:
    vid=device.get('vid')
    board,pid=device['board'],device['pid']
    alias=aliases.get((board,vid if vid is not None else 0x3151,pid))
    if alias:
        board,pid=alias.get('canonical_board',board),alias['canonical_pid']
        vid=alias['canonical_vid']
    if (vid,pid,board)==(0x3151,0x5038,2807):
        # The paired V3 uses a 502F factory matrix, not the usual 5030.
        assert device in retained_trials and (device['brand'],device['model'])==('Akko','5075 V3 HE')
        assert any((c.get('vid'),c['pid'],c['board'],c['token'])==(vid,0x502f,board,device['token']) for c in confirmed)
        receiver=(ROOT/'src/HallJoyRust/src/rongyuan_receiver.rs').read_text(encoding='utf-8')
        assert '((0x3151, 0x5038), 2807) => wired_profile(board, 0x3151, 0x502f)' in receiver
        pid=0x502f
    elif device.get('transport')=='receiver':
        # Receiver5038 is shared: this exception follows exact remote3365 proof,
        # never a USB-only alias. Production-image tests execute the Model gate.
        assert (device['board'],device['pid'],device['brand'],device['model'])==(3365,0x5038,'EPOMAKER','HE108')
        receiver=(ROOT/'src/HallJoyProject/HallJoy/rongyuan_receiver_client.h').read_text(encoding='utf-8')
        policy=(ROOT/'src/HallJoyRust/src/rongyuan.rs').read_text(encoding='utf-8')
        assert '(0x3151, 0x5038, 2807 | 3365 | 4226)' in policy
        assert 'return halljoy_ry_stream_first_rf(vid,pid,board);' in receiver
        assert 'vid==0x3151 && pid==0x5038 && (board==3365 || board==4226)' in receiver
        assert '(keydous || StreamFirstTrial(vid,pid,board)) ? ry_stream::Find(board,0x3151,0x5030)' in receiver
        pid=0x5030
    matches=[m for m in profiles if m['board']==board and m['pid']==pid and (vid is None or m['vid']==vid)]
    assert len(matches)==1 and (matches[0]['brand'],matches[0]['model'])==(device['brand'],device['model'])
    if (board, vid, pid) in mx82_ids:
        assert device in confirmed and int(device['token'], 16) == (vid << 48 | pid << 32 | board)
        continue
    spec=json.loads((ROOT/'tools/layout_catalog.json').read_bytes())['brands'][device['brand']]
    layout=next((m for m in spec['models'] if matches[0]['product'] in m['products']),None)
    if layout is None:
        assert device in retained_trials and int(device['token'],16)==0, device
    else:
        assert int(device['token'],16)==int(hashlib.sha256(layout['id'].encode()).hexdigest()[:16],16)
# A retail row can be Supported on another route or board while a variant
# retains the stream testing notice. Require both exact device entries.
for trial in retained_trials:
    assert not any((trial['token'],trial['pid'])==(m['token'],m['pid']) for m in confirmed)
    assert any(
        (trial['brand'],trial['model'])==(m.get('brand'),m.get('model'))
        and (trial['board'],trial['pid'])!=(m.get('board'),m['pid'])
        for owner in catalog['groups']
        for other in (owner, *owner.get('additional_routes', []))
        for m in other.get('confirmed_devices',[])
    ), trial
profile_names={(m['brand'].lower(),m['model'].lower()) for m in profiles}
catalog_names={(m['brand'].lower(),m['model'].lower())
               for m in group['models']+confirmed+retained_trials}
# 4226 and 3590 share both PID and preset. The backend must use the
# verified board mask instead of suppressing trial notices for the token.
assert (gamakay_ansi['brand'], gamakay_ansi['model'], gamakay_ansi['board']) == ('GamaKay', 'TK75 TMR', 3590)
status = (ROOT / 'src/HallJoyProject/HallJoy/keyboard_support_status.h').read_text(encoding='utf8')
assert 'protocol == 22 && vid == 0x3151 && (pid == 0x5030 || pid == 0x5038) && board == 4226)\n        return ~NoticeMask{RongYuanStream};' in status
assert not any(m['token'] == '8014C5D18BD9F4F0' for m in confirmed)
assert ('gamakay', 'tk75 tmr') not in catalog_names
catalog_names.add((gamakay_ansi['brand'].lower(), gamakay_ansi['model'].lower()))
# The wired TMR route exists only in Rust. Other 38EE:0001 boards use
# the same HID collections, so a product-wide exception would be wrong.
tmr, = (m for m in profiles if m.get('evidence') == 'akko-5075-v5-tmr-rust')
assert (tmr['brand'], tmr['model'], tmr['board']) == ('Akko', '5075 V5 TMR', 3800)
rust_status = (ROOT / 'src/HallJoyRust/src/support_advisory.rs').read_text(encoding='utf8')
assert '(22, 0x38ee, 1, 3951 | 3800) => flags & !RongYuanStream,' in rust_status
assert ('akko', '5075 v5 tmr') not in catalog_names
assert ('akko', '5075 v5 he') in catalog_names
catalog_names.add((tmr['brand'].lower(), tmr['model'].lower()))
assert profile_names==catalog_names, profile_names ^ catalog_names
assert group['protocol']==22 and group['flag']==65536
print(f'RONGYUAN_STREAM_PROFILES=PASS revisions={len(seen)} models={len(group["models"])}')
