#pragma once
#include <cstddef>
#include "halljoy_settings_pages.h"

struct HjProfilesHeader { HallJoySettingsRect bar,status,resume,undo; int left,right,top; };
struct HjProfilesButtons { HallJoySettingsRect button[5]; unsigned enabled; int bottom; };
struct HjProfilesRow { HallJoySettingsRect row,icon,text,title,remove; int next; };
struct HjProfilesPair { HallJoySettingsRect label,field,clear; int height; };
using HjProfilesEmit = bool(*)(void*,unsigned,const wchar_t*,const wchar_t*,const wchar_t*,const wchar_t*,unsigned);
struct HjProfileText { const wchar_t* data; size_t length; };
struct HjProfileRecord { HjProfileText profile,exe,title,path; unsigned key; };
struct HjProfileRequest {
    HjProfileText stage,source,name;
    unsigned flags[5];
    const HjProfileRecord* rows;
    size_t count;
};
extern "C" {
unsigned halljoy_profiles_mode_v1(bool,bool,bool);
bool halljoy_profile_encode_v1(unsigned,const HjProfileRequest*,void*,HjProfilesEmit);
HjProfilesHeader halljoy_profiles_header_v1(unsigned,int,int,int,int);
HjProfilesButtons halljoy_profiles_buttons_v1(unsigned,int,const int*,unsigned,unsigned);
HjProfilesRow halljoy_profiles_rule_v1(unsigned,int,int);
HjProfilesPair halljoy_profiles_pair_v1(unsigned,int,int,int,int);
bool halljoy_catalog_read_v1(const wchar_t*,size_t,unsigned*,void*,HjProfilesEmit);
bool halljoy_publish_profile_v1(const wchar_t*,size_t,const wchar_t*,size_t,bool);
int halljoy_reset_move_v1(bool,unsigned,unsigned);
}
static_assert(sizeof(HjProfilesHeader)==76 && sizeof(HjProfilesButtons)==88 &&
              sizeof(HjProfilesRow)==84 && sizeof(HjProfilesPair)==52);
