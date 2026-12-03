# HallJoy for Linux.
#   make            build ./build/halljoy-linux
#   make check      build and run the unit tests
#   make install    install binary, udev rule, systemd user unit, example config
#                   (honours DESTDIR and PREFIX, used by the Arch PKGBUILD)

CXX      ?= g++
PREFIX   ?= /usr
DESTDIR  ?=
BUILD    ?= build

SHARED   := ../HallJoyProject/HallJoy
UAP      := ../../third_party/UniversalAnalogPluginFixed

CXXFLAGS ?= -O2 -g
override CXXFLAGS += -std=c++20 -Wall -Wextra -Wno-unused-parameter -pthread
override CPPFLAGS += -DHALLJOY_DISABLE_MIDI -I$(SHARED) -I$(UAP) -Isrc
override LDLIBS += -ldl -pthread

# Platform-neutral sources shared with the Windows build: bindings store,
# per-key settings, curve math and the gamepad report builder.
SHARED_SRC := \
	$(SHARED)/bindings.cpp \
	$(SHARED)/key_settings.cpp \
	$(SHARED)/curve_math.cpp \
	$(SHARED)/configured_xusb_builder.cpp

CORE_SRC := \
	src/ini_file.cpp \
	src/linux_config.cpp \
	src/input_curve.cpp \
	src/mapping_engine.cpp \
	src/uinput_pad.cpp

APP_SRC  := src/main.cpp src/wooting_sdk.cpp
TEST_SRC := tests/test_core.cpp

obj = $(patsubst %.cpp,$(BUILD)/obj/%.o,$(subst ../,up/,$(1)))

CORE_OBJ := $(call obj,$(SHARED_SRC) $(CORE_SRC))
APP_OBJ  := $(call obj,$(APP_SRC))
TEST_OBJ := $(call obj,$(TEST_SRC))

.PHONY: all check e2e clean install uninstall
all: $(BUILD)/halljoy-linux

$(BUILD)/halljoy-linux: $(CORE_OBJ) $(APP_OBJ)
	$(CXX) $(CXXFLAGS) $(LDFLAGS) -o $@ $^ $(LDLIBS)

$(BUILD)/test_core: $(CORE_OBJ) $(TEST_OBJ)
	$(CXX) $(CXXFLAGS) $(LDFLAGS) -o $@ $^ $(LDLIBS)

check: $(BUILD)/test_core $(BUILD)/halljoy-linux
	$(BUILD)/test_core
	$(BUILD)/halljoy-linux --check --config examples/halljoy.ini >/dev/null

# End-to-end run through dlopen with a scripted fake SDK, printing frames
# (no /dev/uinput needed).
$(BUILD)/libwooting_analog_sdk.so: tests/fake_sdk/fake_wooting_sdk.cpp
	@mkdir -p $(dir $@)
	$(CXX) $(CXXFLAGS) -shared -fPIC -o $@ $<

e2e: $(BUILD)/halljoy-linux $(BUILD)/libwooting_analog_sdk.so
	sh tests/e2e.sh $(BUILD)

$(BUILD)/obj/up/%.o: ../%.cpp
	@mkdir -p $(dir $@)
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -MMD -MP -c -o $@ $<

$(BUILD)/obj/%.o: %.cpp
	@mkdir -p $(dir $@)
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -MMD -MP -c -o $@ $<

-include $(shell find $(BUILD) -name '*.d' 2>/dev/null)

install: $(BUILD)/halljoy-linux
	install -Dm755 $(BUILD)/halljoy-linux $(DESTDIR)$(PREFIX)/bin/halljoy-linux
	install -Dm644 packaging/udev/70-halljoy-uinput.rules $(DESTDIR)$(PREFIX)/lib/udev/rules.d/70-halljoy-uinput.rules
	install -Dm644 packaging/modules-load/halljoy-uinput.conf $(DESTDIR)$(PREFIX)/lib/modules-load.d/halljoy-uinput.conf
	install -Dm644 packaging/systemd/halljoy.service $(DESTDIR)$(PREFIX)/lib/systemd/user/halljoy.service
	install -Dm644 examples/halljoy.ini $(DESTDIR)$(PREFIX)/share/halljoy/halljoy.ini
	install -Dm644 README.md $(DESTDIR)$(PREFIX)/share/doc/halljoy/README.md

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/halljoy-linux \
		$(DESTDIR)$(PREFIX)/lib/udev/rules.d/70-halljoy-uinput.rules \
		$(DESTDIR)$(PREFIX)/lib/modules-load.d/halljoy-uinput.conf \
		$(DESTDIR)$(PREFIX)/lib/systemd/user/halljoy.service
	rm -rf $(DESTDIR)$(PREFIX)/share/halljoy $(DESTDIR)$(PREFIX)/share/doc/halljoy

clean:
	rm -rf $(BUILD)
