#include "rongyuan_stream_protocol.h"
#include "generated/layout_pipeline/identities.h"
#include "rongyuan_identity_budget.h"
#include "rongyuan_press_timing.h"
#include "rongyuan_stream_reconcile.h"
#include "physical_analog_state.h"
#include "keyboard_support_status.h"
#include "support_notice_catalog.h"
#include <cassert>
#include <fstream>
#include <filesystem>
#include <iostream>
using namespace halljoy;
int main() {
 using namespace ry_stream;
 const auto cmd=Request(0x1b,1);assert(cmd[0]==0 && cmd[1]==0x1b && cmd[2]==1 && cmd[8]==0xe3);
 assert(Request(0x1b,0)[8]==0xe4);
 Sample sample{7,8};unsigned char packet[32]={5,0x1b,0x81,1,14};
 assert(Parse(packet,32,sample) && sample.slot==14 && sample.raw==385);
 packet[31]=1;assert(Parse(packet,32,sample));packet[31]=0;
 packet[0]=4;assert(!Parse(packet,32,sample));packet[0]=5;
 packet[1]=0x1c;assert(!Parse(packet,32,sample));packet[1]=0x1b;
 assert(!Parse(packet,31,sample));packet[4]=128;assert(!Parse(packet,32,sample));packet[4]=14;
 Report features{};assert(!Units(0,features,false) && !Units(0x300,features,true));
 assert(Units(0x300,features,false)==100 && Units(0x500,features,false)==200);
 features[1]=0xe6;features[2]=0xaa;features[3]=2;assert(Units(0x300,features,true)==1000);
 features[3]=3;assert(!Units(0x300,features,true));
 // Exact V4S admission stays separate from V4 HE and the shared receiver.
 const Model* v4s=Find(3793,0x3151,0x5030);
 assert(v4s && v4s!=Find(3496,0x3151,0x5030));
 assert(!Find(3793,0x3151,0x5038) && !Candidate(0x3151,0x5038));
 assert(!Find(3793,0x3151,0x5029) && !Find(3794,0x3151,0x5030));
 unsigned v4sKeys=0;for(unsigned slot=0;slot<128;++slot)v4sKeys+=Decode(v4s->matrix.data()+slot*4)!=0;
 assert(v4sKeys==97 && Decode(v4s->matrix.data()+41*4)==44 && Decode(v4s->matrix.data()+65*4)==0x409);
 Report noFeatures{};
 assert(ModelUnits(*v4s,0x200,noFeatures)==10 && ModelUnits(*v4s,0x300,noFeatures)==100);
 assert(ModelUnits(*v4s,0x500,noFeatures)==100 && !ModelUnits(*v4s,0,noFeatures));
 assert(!ModelUnits(*v4s,65535,noFeatures));
 Report v4sFeatures{};v4sFeatures[1]=0xe6;v4sFeatures[2]=0xaa;
 for(unsigned precision=0;precision<3;++precision){v4sFeatures[3]=precision;assert(ModelUnits(*v4s,0x500,v4sFeatures)==(precision==0?100:precision==1?200:1000));}
 v4sFeatures[3]=3;assert(!ModelUnits(*v4s,0x500,v4sFeatures));
 assert(Units(0x500,noFeatures,false)==200); // neighboring models keep their scale
 for(const auto& alias:kUsbAliases){
  assert(Candidate(alias.vid,alias.pid));
  assert(Find(alias.board,alias.vid,alias.pid)==Find(alias.canonicalBoard,alias.canonicalVid,alias.canonicalPid));
  assert(Find(alias.board,alias.vid,alias.pid) && !Find(alias.board,alias.vid^1,alias.pid));
 }
 // The legacy F68 uses the same exact geometry as its canonical board profile.
 const auto* f68=Find(2634,0x3151,0x5029);
 assert(f68 && f68==Find(2634,0x3151,0x5030));
 const auto f68Token=layout_identity::Token("rongyuan-stream",f68->product);
 assert(f68Token && std::wstring_view(layout_identity::Match(f68Token))==L"FREEWOLF F68 ANSI");
 assert(!keyboard_support::NativeNotice(22,f68Token,true,0x5029) &&
        !keyboard_support::NativeNotice(22,f68Token,true,0x5030));
 assert(keyboard_support::NativeNotice(22,f68Token,true,0x502f)==keyboard_support::RongYuanStream);
 assert(!Find(2594,0x3151,0x5029));
 assert(!layout_identity::Token("rongyuan-stream","RY1B-2594"));
 // FUN60 Pro board 2304 (3151:502D) uses the 2600 profile: all 61 keys,
 // including [ ' \ in slots 68/69/80 (official matrix identical to 2600).
 const Model* fun60=Find(2304,0x3151,0x502d);
 assert(fun60 && fun60->board==2600 && fun60==Find(2600,0x3151,0x5029));
 assert(Decode(fun60->matrix.data()+68*4)==0x2f && Decode(fun60->matrix.data()+69*4)==0x34 &&
        Decode(fun60->matrix.data()+80*4)==0x31);
 assert(!Find(2304,0x3151,0x5029) && !Find(2304,0x3151,0x5030) && !Find(2305,0x3151,0x502d));
 // FUN60 Ultra TMR board 2352 (same USB 3151:5029 as FUN60 Pro 2600) has its own
 // official matrix: RAlt/Fn/Menu/RCtrl sit in slots 59/65/71/77, one column left of 2600.
 const Model* ultra=Find(2352,0x3151,0x5029);
 assert(ultra && ultra->board==2352 && ultra!=Find(2600,0x3151,0x5029) && !Find(2352,0x3151,0x502d));
 assert(Decode(ultra->matrix.data()+59*4)==230 && Decode(ultra->matrix.data()+71*4)==101 &&
        Decode(ultra->matrix.data()+77*4)==228 && !Decode(ultra->matrix.data()+83*4));
 assert(Decode(fun60->matrix.data()+65*4)==230 && Decode(fun60->matrix.data()+83*4)==228);
 unsigned ultraKeys=0;for(unsigned slot=0;slot<128;++slot)ultraKeys+=Decode(ultra->matrix.data()+slot*4)!=0;
 assert(ultraKeys==61);
 // FUN60 Ultra TMR board 2307 on 3151:5030 (official class matrix identical to 2352).
 assert(Find(2307,0x3151,0x5030)==ultra && !Find(2307,0x3151,0x5029) && !Find(2352,0x3151,0x5030));
 // EPOMAKER HE75 V2 TMR board 3613: registries list 3151:5054, the user's keyboard
 // enumerates as 3151:5030 (device log); both reach the same catalog profile.
 const Model* he75tmr=Find(3613,0x3151,0x5054);
 assert(he75tmr && he75tmr->board==3613 && Find(3613,0x3151,0x5030)==he75tmr && !Find(3613,0x3151,0x5029));
 assert(he75tmr!=Find(3518,0x3151,0x5054));
 // IROK Mars68 Pro board 2438 on 3151:5029: own 68-key matrix (RongYuan client class on parent Epa).
 const Model* mars=Find(2438,0x3151,0x5029);
 assert(mars && mars->board==2438 && mars!=ultra && !Find(2438,0x3151,0x5030));
 unsigned marsKeys=0;for(unsigned slot=0;slot<128;++slot)marsKeys+=Decode(mars->matrix.data()+slot*4)!=0;
 assert(marsKeys==68);
 assert(!Find(2609,12625,20513)); // Historical board-number collision: YC3123.
 assert(!Find(2368,12625,20528)); // Different old factory map, not an alias.
 unsigned revisions=0;
 for(const auto& m:kModels) {
  assert(Find(m.board,m.vid,m.pid)==&m && !Find(m.board,m.vid,m.pid^1));
  assert(!Find(m.board+100000,m.vid,m.pid));
  physical_analog::Publication publication;
  unsigned w=999,a=999,s=999,d=999;
  for(unsigned slot=0;slot<128;++slot) {
   const auto hid=Decode(m.matrix.data()+slot*4);if(!hid)continue;
   assert(publication.Bind(static_cast<unsigned char>(slot+1),hid));
   if(hid==26)w=slot;
   if(hid==4)a=slot;
   if(hid==22)s=slot;
   if(hid==7)d=slot;
  }
  assert(w<128 && a<128 && s<128 && d<128);
  // Every factory position must remain independently addressable, not just WASD.
  unsigned expected[physical_analog::kHidCount]{};
  for(unsigned slot=0;slot<128;++slot) {
   const auto hid=Decode(m.matrix.data()+slot*4);if(!hid)continue;
   expected[hid]=std::max(expected[hid],slot+1);
   publication.Publish(static_cast<unsigned char>(slot+1),static_cast<unsigned short>(slot+1),90);
  }
  for(unsigned slot=0;slot<128;++slot) {
   const auto hid=Decode(m.matrix.data()+slot*4);if(!hid)continue;
   assert(publication.Read(hid,91,~std::uint64_t{0}).milli==expected[hid]);
  }
  // Factory split keys may share a HID. Releasing one must preserve the others.
  for(unsigned slot=0;slot<128;++slot) {
   const auto hid=Decode(m.matrix.data()+slot*4);if(!hid)continue;
   publication.Publish(static_cast<unsigned char>(slot+1),0,92);
   unsigned remaining=0;
   for(unsigned other=slot+1;other<128;++other)
    if(Decode(m.matrix.data()+other*4)==hid)remaining=std::max(remaining,other+1);
   assert(publication.Read(hid,93,~std::uint64_t{0}).milli==remaining);
  }

  publication.Publish(static_cast<unsigned char>(w+1),250,100);
  publication.Publish(static_cast<unsigned char>(a+1),500,101);
  // No delta during a stationary hold must not synthesize a release.
  assert(publication.Read(26,60100,~std::uint64_t{0}).milli==250);
  assert(publication.Read(4,60100,~std::uint64_t{0}).milli==500);
  publication.Publish(static_cast<unsigned char>(w+1),0,60101);
  assert(publication.Read(26,60102,~std::uint64_t{0}).milli==0);
  assert(publication.Read(4,60102,~std::uint64_t{0}).milli==500);
  publication.Clear();assert(!publication.Read(4,60103,~std::uint64_t{0}).fresh);
  ++revisions;
 }
 assert(revisions==280); // Includes variants with separately reviewed shared matrices.
 const auto* tk75=Find(4226,0x3151,0x5030);
 const auto* tk75Base=Find(3590,0x3151,0x5030);
 assert(tk75 && tk75Base && tk75->matrix==tk75Base->matrix && tk75->rangeUm==3300);
 assert(!Find(4226,0x3151,0x5038)); // Receiver proof must go through ry_receiver::Model.
 assert(Find(3627,0x379a,0x1803)==Find(2857,0x379a,0x1803));
 assert(Find(3628,0x379a,0x1803)==Find(2857,0x379a,0x1803));
 assert(Find(3629,0x379a,0x1803)==Find(2858,0x379a,0x1803));
 assert(!Find(3629,0x379a,0x1809));
 const auto* fun87=Find(4088,0x38ee,1);
 assert(fun87 && !Find(4088,0x3151,0x5030));
 assert(ModelKey(*fun87,fun87->matrix.data()+78*4)==halljoy::keycode::kOem1);
 const auto* fun60Max=Find(2306,0x3151,0x5030);
 assert(fun60Max && fun60Max!=Find(2307,0x3151,0x5030));
 assert(!Find(2306,0x3151,0x5029) && !Find(2306,0x3151,0x502b));
 assert(Decode(fun60Max->matrix.data()+65*4)==230 && Decode(fun60Max->matrix.data()+83*4)==228);
 assert(Candidate(0x38ee,1));
 for(unsigned board:{3779u,3951u,3964u,4060u}) {
  assert(Find(board,0x38ee,1) && !Find(board,0x38ee,0x40));
 }
 for(unsigned foreign:{3785u,3800u,3853u,4134u})
  assert(!Find(foreign,0x38ee,1));
 physical_analog::Publication aliases;assert(aliases.Bind(1,26)&&aliases.Bind(2,26));
 aliases.Publish(1,500,100);aliases.Publish(2,700,101);aliases.Publish(2,0,102);
 assert(aliases.Read(26,60000,~std::uint64_t{0}).milli==500);
 const auto fixture=std::filesystem::path(__FILE__).parent_path().parent_path().parent_path().parent_path()/"docs/research/rongyuan-stream/gamakay-capture.bin";
 // Exhaustive public wire-format cases do not redistribute a device capture.
 unsigned syntheticFrames=0;
 for(unsigned slot=0;slot<128;++slot) for(unsigned value=0;value<65536;++value) {
  packet[2]=static_cast<unsigned char>(value); packet[3]=static_cast<unsigned char>(value>>8);
  packet[4]=static_cast<unsigned char>(slot);
  assert(Parse(packet,32,sample) && sample.slot==slot && sample.raw==value);
  ++syntheticFrames;
 }
 unsigned frames=0,maximum=0;
 if(std::filesystem::exists(fixture)) {
  std::ifstream file(fixture,std::ios::binary);assert(file);
  while(file.read(reinterpret_cast<char*>(packet),32)) {assert(Parse(packet,32,sample));maximum=std::max(maximum,sample.raw);++frames;}
  assert(frames==4898 && maximum==385 && file.gcount()==0);
 } else {
  std::cout<<"PRIVATE_CAPTURE_REPLAY=NOT_RUN (capture is not distributed)\n";
 }
 // Press timing (tester report 2026-10-16: wired M1 V5 TMR sometimes lags).
 {
  PressTiming timing;PressRecord rec{};
  constexpr std::int64_t ms=1000;
  // Normal: travel starts before Windows' key-down, stream release 2 ms after key-up.
  assert(!timing.Sample(0x1a,40,0,0,rec) && !timing.Sample(0x1a,500,10*ms,1,rec));
  assert(!timing.OsKey(0x1a,true,15*ms,3,rec) && !timing.OsKey(0x1a,true,45*ms,0,rec)); // typematic repeat
  assert(!timing.Sample(0x1a,850,30*ms,0,rec) && !timing.OsKey(0x1a,false,100*ms,0,rec));
  assert(timing.Sample(0x1a,0,102*ms,0,rec));
  assert(rec.hid==0x1a && rec.os && rec.stream && rec.leadUs==15*ms && rec.downWaitUs==0 && rec.upWaitUs==2*ms);
  assert(rec.samples==4 && rec.peak==850 && rec.maxGapUs==72*ms && rec.backlog==1 && rec.uiDelayMs==3 && rec.durationUs==102*ms);
  // The reported symptom: Windows has the key, the stream follows much later.
  assert(!timing.OsKey(0x1a,true,1000*ms,0,rec) && !timing.Sample(0x1a,700,1200*ms,24,rec));
  assert(!timing.OsKey(0x1a,false,1300*ms,0,rec) && timing.Sample(0x1a,0,1450*ms,0,rec));
  assert(rec.downWaitUs==200*ms && rec.leadUs==-200*ms && rec.upWaitUs==150*ms && rec.backlog==24);
  // Windows-only press: the stream never reported the key.
  assert(!timing.OsKey(0x1a,true,2000*ms,0,rec) && timing.OsKey(0x1a,false,2100*ms,0,rec));
  assert(rec.os && !rec.stream && rec.samples==0 && rec.afterReleaseUs==550*ms && rec.durationUs==100*ms);
  // Stream-only light touch; a lone zero and foreign usages are ignored.
  assert(!timing.Sample(0x16,0,0,0,rec) && !timing.Sample(0x200,500,0,0,rec) && !timing.OsKey(0x16,false,0,0,rec));
  assert(!timing.Sample(0x16,45,3000*ms,0,rec) && timing.Sample(0x16,0,3020*ms,0,rec));
  assert(!rec.os && rec.stream && rec.durationUs==20*ms && rec.afterReleaseUs==-1);
 }
 // Stream/table reconciliation (tester log 2026-10-21: a key stayed at ~75 after a multi-key release).
 {
  Reconcile r;r.Reset();std::vector<Reconcile::Correction> out;
  std::array<std::uint16_t,32> table{};
  assert(r.NextPage()==-1);                       // idle keyboard: no table reads
  r.Stream(33,400);r.Stream(33,150);              // slot 33 = page 1; the zero report was lost
  assert(r.NextPage()==1);
  auto seqs=r.Before(1);table[1]=0;
  r.Table(1,seqs,table.data(),out);
  assert(out.size()==1 && out[0].slot==33 && out[0].raw==0 && out[0].stream==150 && r.Accept(out[0]));
  r.Stream(out[0].slot,out[0].raw);              // reader applied it
  assert(r.NextPage()==-1);
  // Held key: the table confirms the stream value, then nothing is read until it changes.
  out.clear();r.Stream(5,870);assert(r.NextPage()==0);
  seqs=r.Before(0);table={};table[5]=870;r.Table(0,seqs,table.data(),out);
  assert(out.empty() && r.NextPage()==-1);
  // A newer stream sample after the read started wins over the table value.
  r.Stream(5,600);seqs=r.Before(0);table[5]=870;r.Table(0,seqs,table.data(),out);
  assert(out.size()==1 && r.Accept(out[0]));r.Stream(5,300);assert(!r.Accept(out[0]));
  // Mid-release read: the table value is applied and read again until it matches.
  out.clear();r.Stream(5,300);seqs=r.Before(0);table[5]=120;r.Table(0,seqs,table.data(),out);
  assert(out.size()==1 && r.Accept(out[0]));r.Stream(5,120);assert(r.NextPage()==0);
  out.clear();seqs=r.Before(0);table[5]=0;r.Table(0,seqs,table.data(),out);
  assert(out.size()==1 && out[0].raw==0 && r.Accept(out[0]));r.Stream(5,0);assert(r.NextPage()==-1);
  // A missed press is also corrected when its page is read for another key.
  out.clear();r.Stream(7,500);seqs=r.Before(0);table={};table[7]=500;table[9]=640;r.Table(0,seqs,table.data(),out);
  assert(out.size()==1 && out[0].slot==9 && out[0].raw==640 && r.Accept(out[0]));
  assert(r.Before(9).size()==32 && r.NextPage()!=2);  // out-of-range page reads nothing
 }
 {
  // Identity budget (ATTACK SHARK X82HE log 2026-10-24): two answered rejections, then
  // replies lost in another backend's traffic. Those failures count once the path was
  // rejected, so probing stops at the limit instead of every second forever.
  IdentityBudget budget;const std::wstring shark=L"x82he",other=L"m1v5";
  assert(!budget.Failed(other,false) && !budget.Exhausted(other));  // no rejection yet: not counted
  assert(budget.Failed(shark,true)==1 && budget.Failed(shark,true)==2 && !budget.Exhausted(shark));
  assert(budget.Failed(shark,false)==3 && budget.Exhausted(shark) && !budget.Exhausted(other));
  budget.Reset();assert(!budget.Exhausted(shark) && !budget.Failed(shark,false));  // device change
 }
 std::cout<<"SYNTHETIC_WIRE_CASES="<<syntheticFrames<<"\n";
 using namespace keyboard_support;
 assert(NativeNotice(22,0,true)==RongYuanStream && NativeNotice(22,0,false)==0);
 SetSearchObservation(true,true,RongYuanStream);assert(GetStatusSnapshot().frozenModels==RongYuanStream);
 std::cout<<"RONGYUAN_STREAM=PASS revisions="<<revisions<<" captured_frames="<<frames<<" stationary_hold release aliases disconnect malformed precision identity notices press_timing reconcile identity_budget\n";
}
