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
from urx_core75he_profiles import checked_urx_core75he
profiles.extend(checked_urx_core75he())
seen = set()
for m in profiles:
    key = (m['board'], m['vid'], m['pid'])
    assert key not in seen
    seen.add(key)
    if m.get('evidence') in ('keydous-nj98v4s.json', 'akko-5075-v5-he.json', 'urx-core75he.json'):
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
# A confirmed device may name an approved alias tuple: the yellow notice compares the
# USB PID the keyboard actually reports, which is the alias PID for such a revision.
aliases={(a['board'],a['vid'],a['pid']):(a.get('canonical_board',a['board']),a['canonical_pid'])
         for a in json.loads((ROOT/'docs/research/usb-identity-audit/approved-aliases.json').read_bytes())['aliases']}
for device in confirmed + retained_trials:
    board,pid=aliases.get((device['board'],12625,device['pid']),(device['board'],device['pid']))
    if device.get('transport')=='receiver':
        # Receiver5038 is shared: this exception follows exact remote3365 proof,
        # never a USB-only alias. Production-image tests execute the Model gate.
        assert (device['board'],device['pid'],device['brand'],device['model'])==(3365,0x5038,'EPOMAKER','HE108')
        receiver=(ROOT/'src/HallJoyProject/HallJoy/rongyuan_receiver_client.h').read_text(encoding='utf-8')
        assert 'return vid==0x3151 && pid==0x5038 && board==3365;' in receiver
        assert '(keydous || He108Trial(vid,pid,board)) ? ry_stream::Find(board,0x3151,0x5030)' in receiver
        pid=0x5030
    matches=[m for m in profiles if m['board']==board and m['pid']==pid]
    assert len(matches)==1 and (matches[0]['brand'],matches[0]['model'])==(device['brand'],device['model'])
    spec=json.loads((ROOT/'tools/layout_catalog.json').read_bytes())['brands'][device['brand']]
    layout=next((m for m in spec['models'] if matches[0]['product'] in m['products']),None)
    if layout is None:
        assert device in retained_trials and int(device['token'],16)==0, device
    else:
        assert int(device['token'],16)==int(hashlib.sha256(layout['id'].encode()).hexdigest()[:16],16)
# A retail row can be Supported on another route while a different board
# retains the stream testing notice. Require both exact device entries.
for trial in retained_trials:
    assert not any((trial['token'],trial['pid'])==(m['token'],m['pid']) for m in confirmed)
    assert any(
        (trial['brand'],trial['model'])==(m.get('brand'),m.get('model'))
        and (trial['board'],trial['pid'])!=(m.get('board'),m['pid'])
        for owner in catalog['groups']
        for other in (owner, *owner.get('additional_routes', [])) if other is not group
        for m in other.get('confirmed_devices',[])
    ), trial
profile_names={(m['brand'].lower(),m['model'].lower()) for m in profiles}
catalog_names={(m['brand'].lower(),m['model'].lower())
               for m in group['models']+confirmed+retained_trials}
assert profile_names==catalog_names
assert group['protocol']==22 and group['flag']==65536
print(f'RONGYUAN_STREAM_PROFILES=PASS revisions={len(seen)} models={len(group["models"])}')
