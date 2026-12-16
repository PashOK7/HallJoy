"""Generate reviewed Keychron presets from pinned sources; no HID access.

Overrides below are physical UAP key identities, not guesses based on captions.
Source: overlay/Soup/soup/AnalogueKeyboard.cpp layout_keychron_{k2,q3,q5}_he.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path
import layout_import as m
import keychron_firmware_keymap as firmware

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT/'docs/research/keychron-catalog-sources'
OUTPUT = ROOT/'docs/exports/keychron-he'
HEADER = ROOT/'src/HallJoyProject/HallJoy/keychron_catalog_layouts.h'
IDENTITIES = ROOT/'src/HallJoyProject/HallJoy/keychron_layout_identities.h'
UAP = ROOT/'third_party/UniversalAnalogPluginFixed'
MODELS = [
    ('k2', 'k2_he/ansi_rgb', 0x0E20, {
        '0,15': ('RGB_MOD', 0x404, 'RGB'), '5,10': ('FN_WIN', 0x409, 'Fn')}),
    ('q3', 'q3_he/ansi_encoder', 0x0B30, {
        '5,5': ('KC_MUTE', None, 'Knob'), '0,14': ('KC_CTANA', 0x403, 'Cortana'),
        '0,15': ('RGB_MOD', 0x404, 'RGB'), '5,11': ('FN_WIN', 0x409, 'Fn')}),
    ('q5', 'q5_he/ansi_encoder', 0x0B50, {
        '0,15': ('_______', 0x403, 'F13'), '0,16': ('_______', 0x404, 'F14'),
        '0,17': ('_______', 0x405, 'F15'), '0,18': ('KC_MUTE', None, 'Knob'),
        '5,10': ('FN_WIN', 0x409, 'Fn')}),
]

# Exact factory sources, including region-specific matrix positions. These are
# physical layer/RGB identities in HallJoy's existing UAP convention. Encoders
# are excluded: a consumer mute action is not a keyboard-page mute usage.
ADDITIONS = [
    ('k6_ansi','k6_he/ansi',0x0E60), ('q2_ansi','q2_he/ansi_encoder',0x0B20),
    ('q4_ansi','q4_he/ansi',0x0B40),
]

MORE = [
    ('k2_iso','k2_he/iso',0x0E21), ('k2_jis','k2_he/jis',0x0E22),
    ('k4_iso','k4_he/iso',0x0E41), ('k4_jis','k4_he/jis',0x0E42),
    ('k8_ansi','k8_he/ansi',0x0E80), ('k8_iso','k8_he/iso',0x0E81), ('k8_jis','k8_he/jis',0x0E82),
    ('k10_ansi','k10_he/ansi',0x0EA0), ('k10_iso','k10_he/iso',0x0EA1),
    ('q1_iso','q1_he/iso_encoder',0x0B11), ('q1_jis','q1_he/jis_encoder',0x0B12),
    ('q3_iso','q3_he/iso_encoder',0x0B31), ('q3_jis','q3_he/jis_encoder',0x0B32),
    ('q5_iso','q5_he/iso_encoder',0x0B51), ('q5_jis','q5_he/jis_encoder',0x0B52),
    ('q6_ansi','q6_he/ansi_encoder',0x0B60), ('q6_iso','q6_he/iso_encoder',0x0B61), ('q6_jis','q6_he/jis_encoder',0x0B62),
    ('q12_ansi','q12_he/ansi_encoder',0x0BC0), ('q12_iso','q12_he/iso_encoder',0x0BC1),
]


def reviewed_fixes(model, definition, info, code):
    unresolved = m.convert(definition, info, code, 'WIN_BASE')['unresolved']
    fixes = {}
    if model == 'q5_iso':
        # Unlike ANSI/JIS, ISO spells these actions out instead of inheriting
        # them. Their physical UAP identities are still OEM 1/2/3, not F13..15.
        factory = m.factory_map(info,code,'WIN_BASE')
        for col in (15,16,17):
            token = 'KC_F'+str(col-2)
            m.require(factory[0,col] == token, 'Q5 ISO physical key changed')
            fixes[f'0,{col}'] = (token,0x403+col-15,'F'+str(col-2))
    for key in unresolved:
        token = key['token']
        position = ','.join(map(str,key['matrix']))
        if token in ('FN_WIN','FN1_WIN','MO(WIN_FN)'):
            value = (0x409, 'Fn')
        elif model in ('k6_ansi','q2_ansi','q4_ansi') and token in ('MO(FN1)','MO(FN2)'):
            value = (0x408, 'Fn2')
        elif token == 'UG_NEXT':
            value = (0x404, 'RGB')
        elif token == 'KC_CTANA':
            value = (0x403, 'Cortana')
        elif token == 'KC_MUTE' and model.startswith('q'):
            value = (None, 'Knob')
        elif token == '_______' and model == 'q5_jis' and position in ('0,15','0,16','0,17'):
            value = (0x403+key['matrix'][1]-15, 'F'+str(key['matrix'][1]-2))
        else:
            raise m.ImportErrorDetail(f'Unreviewed {model}: {key}')
        fixes[position] = (token,*value)
    return fixes


def legacy_transport_maps():
    """Keep the live UAP slot maps, including its shared regional tables."""
    soup = UAP/'overlay/Soup/soup'
    matrices = (soup/'AnalogueKeyboard.cpp').read_text(encoding='utf-8')
    scancodes = (soup/'HidScancode.hpp').read_text(encoding='utf-8')
    plugin = (UAP/'main.cpp').read_text(encoding='utf-8')
    hid_values = {name:int(value, 16) for name,value in
                  re.findall(r'\b(HID_\w+)\s*=\s*(0x[0-9a-fA-F]+)', scancodes)}
    reverse = scancodes.split('soup_key_to_hid_scancode(uint8_t scancode)', 1)[1]
    key_codes = {key:hid_values[hid] for key,hid in
                 re.findall(r'case\s+(KEY_\w+):\s*return\s+(HID_\w+);', reverse)}
    plugin_map = plugin.split('mapToWootingKey(soup::Key key)', 1)[1].split('using event_handler_t', 1)[0]
    key_codes.update((key,int(value, 16)) for key,value in
                     re.findall(r'case\s+soup::(KEY_\w+):\s*return\s+(0x[0-9a-fA-F]+);', plugin_map))
    key_codes['KEY_NONE'] = 0
    families = [
        (0x3434, (0x0B10, 0x0B11, 0x0B12), 'keychron_q1_he'),
        (0x3434, (0x0B30,), 'keychron_q3_he'),
        (0x3434, (0x0B50,), 'keychron_q5_he'),
        (0x3434, (0x0E20, 0x0E21, 0x0E22), 'keychron_k2_he'),
        (0x3434, (0x0E40,), 'keychron_k4_he_ansi'),
        (0x362D, (0x0610,), 'lemokey_p1_he_ansi'),
        (0x362D, (0x0611,), 'lemokey_p1_he_iso'),
    ]
    for vid,pids,name in families:
        body = re.search(r'layout_'+name+r'\[\]\s*=\s*\{(.*?)\};', matrices, re.S)
        m.require(body is not None, f'Missing UAP matrix: {name}')
        values = [value.strip() for value in re.sub(r'/\*.*?\*/|//[^\n]*', '', body[1], flags=re.S).split(',')
                  if value.strip()]
        rows,cols = map(int, values[:2])
        hids = [key_codes[value] for value in values[2:]]
        occupied = [hid for hid in hids if hid]
        m.require(len(hids) == rows*cols and len(set(occupied)) == len(occupied), f'Ambiguous UAP matrix: {name}')
        yield vid,pids,name,rows,cols,hids


def products():
    result = {}
    header = ['// Generated by tools/build_keychron_layouts.py; do not hand-edit.', '#pragma once']
    identities = []
    names = []
    transport = ['// Generated by tools/build_keychron_layouts.py; inside Soup namespace.', '#pragma once']
    native_transport = ['// Generated by tools/build_keychron_layouts.py.', '#pragma once',
                        '#include <cstdint>', 'namespace halljoy::keychron_far {']
    native_models = []
    legacy = list(legacy_transport_maps())
    legacy_pids = {pid for vid, pids, *_ in legacy if vid == 0x3434 for pid in pids}
    for model, path, pid, fixes in MODELS + [(a,b,c,None) for a,b,c in MORE] + [(a,'firmware',b,None) for a,b,_,_ in firmware.TABLES] + [(a,b,c,None) for a,b,c in ADDITIONS]:
        vpid = 0x34340000 + pid
        inputs = {'launcher': SOURCE/(str(vpid)+'-launcher.json'),
                  'info': SOURCE/('qmk' if fixes is not None else 'qmk-2025q3')/path/('info.json' if fixes is not None else 'keyboard.json'),
                  'keymap': SOURCE/('qmk' if fixes is not None else 'qmk-2025q3')/path/'keymaps/default/keymap.c'}
        offset = None
        if path == 'firmware':
            inputs,definition,info,code,fixes,offset = firmware.prepare(SOURCE,model,pid)
        else:
            definition = m.read_json(inputs['launcher'])[0]
            info = m.read_json(inputs['info'])[0]
            code = m.read_source(inputs['keymap'])[0]
            if fixes is None:
                fixes = reviewed_fixes(model, definition, info, code)
        overrides = {}
        for position, (token, hid, label) in fixes.items():
            value = dict(vendorProductId=vpid, token=token,
                         reason=f'Reviewed UAP {model.upper()} physical matrix identity at {position}')
            if hid is None:
                value.update(exclude=True)
            else:
                value.update(hid=hid, label=label)
            overrides[position] = value
        report = m.convert(definition, info, code, 'WIN_BASE', overrides)
        m.require(report['status'] == 'ready', 'Unreviewed actions remain')
        parts = model.split('_')
        family, variant = parts[0],parts[-1] if len(parts)>1 else 'ansi'
        report['name'] = f'Keychron {family.upper()} HE '+('8K ' if '8k' in parts else '')+variant.upper()
        if offset is not None:
            report['factoryTableOffset'] = offset
        if pid not in legacy_pids:
            rows, cols = definition['matrix']['rows'], definition['matrix']['cols']
            m.require(0 < rows * cols <= 132, f'FAR matrix exceeds decoder capacity: {model}')
            physical = [0] * (rows * cols)
            for key in report['keys']:
                r, c = key['matrix']
                physical[r * cols + c] = key['hid']
            native_transport.append(f'inline constexpr std::uint16_t {model}[] = {{')
            for r in range(rows):
                native_transport.append('    ' + ', '.join(f'0x{value:03x}' for value in physical[r*cols:(r+1)*cols]) + ',')
            native_transport.append('};')
            # These variants have a model-specific stock decoder in Rust.
            stock_reviewed = model.startswith('k3_') or '_8k_' in model
            native_models.append((0x3434, pid, rows, cols, not stock_reviewed, model))
            if model in ('k6_ansi', 'q2_ansi', 'q4_ansi'):
                matrix = [{0: 'KEY_NONE', 0x409: 'KEY_FN', 0x408: 'KEY_OEM_4'}.get(hid,
                    f'hid_scancode_to_soup_key({hid})') for hid in physical]
                transport.append(f'static constexpr uint8_t halljoy_{model}[] = {{ {rows}, {cols},')
                for r in range(rows):
                    transport.append('    ' + ', '.join(matrix[r * cols:(r + 1) * cols]) + ',')
                transport.append('};')
        identities.append((pid, definition['matrix']['rows'], definition['matrix']['cols'], report['name']))
        names.append((model,report['name']))
        report['sources'] = {key: dict(path=p.relative_to(ROOT).as_posix(), sha256=hashlib.sha256(p.read_bytes()).hexdigest()) for key,p in inputs.items()}
        result[OUTPUT/(report['name']+'.ini')] = m.ini_text(report).encode('utf-16')
        result[OUTPUT/(model+'-review.json')] = (json.dumps(report, indent=2)+'\n').encode()
        header.append(f'static const KeyDef g_catalog_{model}[] = {{')
        for key in report['keys']:
            label = json.dumps(key['label'], ensure_ascii=True)
            fields = [key['hid'], key['y']//46, key['x'], key['w'], key['h'], key['y']]
            if key.get('notchW'):
                fields += [key['notchW'],key['notchY']]
            header.append('    {L%s, %s},' % (label, ', '.join(map(str,fields))))
        header.append('};')
    result[HEADER] = ('\n'.join(header)+'\n').encode()
    registry = ['// Generated by tools/build_keychron_layouts.py.', '#pragma once', '#define HALLJOY_KEYCHRON_CATALOG_PRESETS \\']
    registry += [f'    {{ L"{name}", g_catalog_{model}, (int)std::size(g_catalog_{model}), L"Keychron" }},' + (' \\' if i+1<len(names) else '') for i,(model,name) in enumerate(names)]
    result[HEADER.with_name('keychron_catalog_presets.h')] = ('\n'.join(registry)+'\n').encode()
    table = ['// Generated exact identities; geometry and matrix verified offline.', '#pragma once',
             'namespace halljoy::layout_selection {',
             'struct Identity { unsigned pid, rows, columns; const wchar_t* name; };',
             'inline constexpr Identity kKeychronLayouts[] = {',
             '    {0x0E40,6,19,L"Keychron K4 HE ANSI - Imported"},',
             '    {0x0B10,6,15,L"Keychron Q1 HE ANSI - Imported"},']
    table += [f'    {{0x{pid:04X},{rows},{cols},L"{name}"}},' for pid,rows,cols,name in identities]
    table += ['};','}']
    result[IDENTITIES] = ('\n'.join(table)+'\n').encode()
    result[ROOT/'third_party/UniversalAnalogPluginFixed/halljoy_keychron_known_maps.h'] = ('\n'.join(transport)+'\n').encode()
    for vid,pids,name,rows,cols,hids in legacy:
        native_transport.append(f'inline constexpr std::uint16_t {name}[] = {{')
        for r in range(rows):
            native_transport.append('    ' + ', '.join(f'0x{value:03x}' for value in hids[r*cols:(r+1)*cols]) + ',')
        native_transport.append('};')
        native_models.extend((vid,pid,rows,cols,False,name) for pid in pids)
    native_transport += ['struct Model { std::uint16_t vid, pid; std::uint8_t rows, columns; bool farOnly; const std::uint16_t* hids; };',
                         'inline constexpr Model models[] = {']
    native_transport += [f'    {{0x{vid:04x}, 0x{pid:04x}, {rows}, {cols}, {str(far_only).lower()}, {model}}},'
                         for vid,pid,rows,cols,far_only,model in native_models]
    native_transport += ['};', '}']
    result[HEADER.with_name('keychron_far_maps.h')] = ('\n'.join(native_transport)+'\n').encode()
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--update', action='store_true', help='Regenerate reviewed outputs after backing up the source tree')
    args = parser.parse_args()
    outputs = products()
    previous = {path:path.read_bytes() if path.exists() else None for path in outputs}
    for path, data in outputs.items():
        if args.check:
            m.require(path.read_bytes() == data, f'Stale generated file: {path}')
        elif args.update:
            m.require((path.read_bytes() if path.exists() else None) == previous[path], f'Concurrent change: {path}')
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        elif path.exists():
            m.require(path.read_bytes() == data, f'Refusing to overwrite changed generated file: {path}')
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open('xb') as stream:
                stream.write(data)
    print(f'KEYCHRON_CATALOG_GENERATION=PASS models={len(MODELS)+len(MORE)+len(firmware.TABLES)+len(ADDITIONS)}')
