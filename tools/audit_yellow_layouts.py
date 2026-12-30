"""Reconcile every experimental model with the production-compiled layout catalog.

Layout gaps are allowed; this report records them instead of inventing geometry.
Run again after any support batch, using the profile simulator's TSV export.
"""
import argparse
import collections
import json
import re
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]


def norm(s):return re.sub('[^a-z0-9]','',s.lower())


def audit(catalog):
    exported = [line.split('\t') for line in Path(catalog).read_text(encoding='utf-8').splitlines()]
    names = {row[1] for row in exported}
    notices=json.loads((ROOT/'docs/development/keyboard_support_notices.json').read_bytes())
    specs=json.loads((ROOT/'tools/layout_catalog.json').read_bytes())['brands']
    tokens={p:m for spec in specs.values() for m in spec.get('models',[]) for p in m['products']}
    # Native Rust additions have no entry in the frozen C++ layout pipeline.
    path = 'docs/research/rongyuan-stream/akko_5075_v5_tmr_ansi.json'
    tmr = json.loads((ROOT/path).read_bytes())
    assert tmr['identity']['products'] == ['RY1B-3800'] and tmr['identity']['requiresVerifiedSession']
    assert tmr['identity']['protocol'] == 'rongyuan-stream' and 'RY1B-3800' not in tokens
    tokens['RY1B-3800'] = {'source':path}
    geometry = [(k['hid'],k['x'],k['y'],k['w'],k['h'],k['label']) for k in tmr['keys']]
    compiled = [(*map(int, row[3:8]), row[10]) for row in exported
                if row[1] == tmr['name']]
    assert compiled == geometry and len(compiled) == 83, 'TMR compiled ANSI geometry'
    profiles=json.loads((ROOT/'docs/research/rongyuan-stream/profiles.json').read_bytes())
    for additional in ('fun60-max-2306', 'fun87-he-4088'):
        profiles.append(json.loads((ROOT/f'docs/research/rongyuan-stream/{additional}.json').read_bytes())['profile'])
    profiles.append(json.loads((ROOT/'docs/research/rongyuan-stream/akko-5075-v3-he.json').read_bytes()))
    fun60_he = json.loads((ROOT/'docs/research/rongyuan-stream/fun60-ultra-he.json').read_bytes())
    profiles.extend(fun60_he['models'])
    # Supplemental v4 evidence does not rewrite the frozen original client batch.
    from keydous_nj98v4s import checked_profile
    from akko_5075_v5_profiles import checked_akko5075_profiles
    from urx_core75he_profiles import checked_urx_core75he
    profiles.append(checked_profile())
    profiles.extend(checked_akko5075_profiles())
    profiles.extend(checked_urx_core75he())
    held={r['product']:r['reason'] for r in json.loads((ROOT/'docs/research/rongyuan-layouts/inventory.json').read_bytes())['held']}
    aliases={('ATTACK SHARK','X65'):'ATTACK SHARK X65 Pro HE ANSI',
             ('AULA','WIN 68 HE'):'Aula WIN 68 HE Standard ANSI',
             ('AULA','WIN 68 HE MAX'):'Aula WIN 68 HE PRO / MAX ANSI',
             # One Sheet row, three official firmware products (iLLumiPC names).
             ('Redragon','K686 HE'):('Redragon K686BG-RGB-M ANSI','Redragon K686BG-RGB-M ISO','Redragon K686RGB-M ISO'),
             ('Redragon','Kumara RT Magnetic K552-M'):('Redragon K552-M ANSI','Redragon K552-M ISO','Redragon K552-M ABNT2')}
    rows=[]
    for group in notices['groups']:
        for model in group['models']:
            brand,label=model['brand'],model['model']
            r=dict(brand=brand,model=label,protocolGroup=group['id'])
            if (brand, label) == ('Bloody', 'MS98 Plus'):
                assert group['id'] == 'Bloody'
                name = 'Bloody MS98 Plus ANSI'
                keys = [row for row in exported if row[1] == name]
                codes = {int(row[3]) for row in keys}
                assert len(keys) == len(codes) == 99 and {0x46, 0x58, 0x62, 0x409} <= codes, name
                r.update(coverage='complete', presets=[name])
            elif group['id']=='RongYuanStream':
                revisions=[p for p in profiles if norm(p['brand'])==norm(brand) and norm(p['model'])==norm(label)]
                assert revisions,(brand,label)
                covered=[p for p in revisions if p['product'] in tokens]
                selectors=sorted({tokens[p['product']]['source'] for p in covered})
                presets=[]
                for path in selectors:
                    name = json.loads((ROOT/path).read_bytes())['name']
                    # Board 3703's historical selector contains the region twice.
                    if name == 'EPOMAKER G84 HE JIS JIS' and 'EPOMAKER G84 HE JIS' in names:
                        name = 'EPOMAKER G84 HE JIS'
                    assert name in names, name
                    presets.append(name)
                r.update(coverage='complete' if len(covered)==len(revisions) else 'partial' if covered else 'missing',
                         presets=presets,coveredBoards=[p['board'] for p in covered],
                         skipped=[dict(board=p['board'],reason=held.get(p['product'],'no exact preset')) for p in revisions if p not in covered])
            else:
                prefix='IPI' if brand=='IPI / QBZ' else brand
                matches=[]
                for name in names:
                    # Exact individual or explicit combined selector members only.
                    if not norm(name).startswith(norm(prefix)):continue
                    tail=re.sub(r' (ANSI|ISO|JIS|ABNT2)$','',name)[len(prefix):].strip()
                    members=tail.split(' + ')
                    if any(norm(label)==norm(part) for part in members):matches.append(name)
                explicit=aliases.get((brand,label))
                for name in ((explicit,) if isinstance(explicit,str) else explicit or ()):
                    assert name in names,name;matches.append(name)
                if brand=='AULA' and label=='WIN 68 HE PRO':
                    name='Aula WIN 68 HE PRO / MAX ANSI';assert name in names;matches.append(name)
                reason=('Vendor renderer derives geometry from runtime layout and model-specific transforms; no simple exact preset admitted in this batch.'
                        if group['id']=='SparkLinkV2' else 'No exact ready geometry preset; intentionally deferred instead of guessing.')
                r.update(coverage='existing' if matches else 'missing',presets=sorted(set(matches)))
                if not matches:r['reason']=reason
            rows.append(r)
    assert len({(r['brand'],r['model']) for r in rows})==len(rows)
    return dict(schema=1,meaning='Visual layout coverage only; does not change analog support status. Existing means a named preset, not all regional revisions or verified auto selection.',
                counts=dict(collections.Counter(r['coverage'] for r in rows)),models=rows)


if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('catalog');p.add_argument('--output',type=Path);a=p.parse_args()
    report=audit(a.catalog)
    if a.output:
        data=(json.dumps(report,indent=2)+'\n').encode();before=a.output.read_bytes() if a.output.exists() else None
        assert (a.output.read_bytes() if a.output.exists() else None)==before
        with a.output.open('wb' if before is not None else 'xb') as f:f.write(data)
    print('YELLOW_LAYOUT_AUDIT=PASS',len(report['models']),report['counts'])
