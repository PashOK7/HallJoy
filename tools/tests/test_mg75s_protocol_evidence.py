"""Guard the independently acquired RF opcode against matching host/mock mistakes."""
from pathlib import Path
import hashlib,json,re,unittest
ROOT=Path(__file__).resolve().parents[2]
FACTS=ROOT/'docs/research/monsgeek-mg75s-protocol-facts.json'
class Mg75sProtocolEvidence(unittest.TestCase):
 def test_host_and_transport_fixture_use_manufacturer_rf_opcode(self):
  facts=json.loads(FACTS.read_bytes());expected=facts['rf_version_command']
  host=(ROOT/'src/HallJoyProject/HallJoy/rongyuan_snapshot_backend.cpp').read_text(encoding='utf-8-sig')
  query=re.search(r'auto request=mg::Request\((0x[0-9a-f]+)\);',host)
  self.assertIsNotNone(query);self.assertEqual(int(query[1],16),expected)
  fixture=(ROOT/'src/HallJoyProject/HallJoy/rongyuan_snapshot_self_test.h').read_text(encoding='utf-8-sig')
  command=re.search(r'cmd==(0x[0-9a-f]+) && yc',fixture)
  self.assertIsNotNone(command);self.assertEqual(int(command[1],16),expected)
  self.assertEqual(facts['reply_prefix'],[expected,0,2])
 def test_legacy_metadata_uses_independent_commands(self):
  facts=json.loads(FACTS.read_bytes())
  host=(ROOT/'src/HallJoyProject/HallJoy/rongyuan_snapshot_backend.cpp').read_text(encoding='utf-8-sig')
  profile=re.search(r'profileCommand=yc\?(0x[0-9a-f]+)',host)
  matrix=re.search(r'matrixCommand=yc\?(0x[0-9a-f]+)',host)
  self.assertEqual(int(profile[1],16),facts['legacy_profile_command'])
  self.assertEqual(int(matrix[1],16),facts['legacy_matrix_command'])
  self.assertIn('mg::Request(0x89,profile,std::uint8_t(page))',host)
  source=ROOT/facts['legacy_producer']['path']
  if not source.exists():self.skipTest('Private legacy producer is not redistributed')
  raw=source.read_bytes();self.assertEqual(hashlib.sha256(raw).hexdigest(),facts['legacy_producer']['sha256'])
  text=raw.decode('utf-8');start=text.index('Mj=function');end=text.index('u}(pj)',start);body=text[start:end]
  for name,key in [('PROFILE','legacy_profile_command'),('KEYMATRIX','legacy_matrix_command')]:
   cmd=int(re.search(r'"FEA_CMD_GET_'+name+r'",(\d+)',body)[1]);self.assertEqual(cmd,facts[key])
 def test_retained_primary_source_confirms_extracted_fact(self):
  facts=json.loads(FACTS.read_bytes());source=ROOT/facts['manufacturer_parent']['path']
  if not source.exists():self.skipTest('Private manufacturer source is not redistributed')
  raw=source.read_bytes();self.assertEqual(hashlib.sha256(raw).hexdigest(),facts['manufacturer_parent']['sha256'])
  opcode=int(re.search(r'FEA_CMD_GET_RF_VERSION=(\d+);',raw.decode('utf-8'))[1])
  self.assertEqual(opcode,facts['rf_version_command'])
if __name__=='__main__':unittest.main()
