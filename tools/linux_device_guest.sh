#!/bin/busybox sh
# QEMU initramfs entry point. Never run this script on a workstation.
set -eu
[ "$$" = 1 ] && [ -f /qa/halljoy-fixture ] || exit 1
export PATH=/bin
/bin/busybox --install -s /bin
mount -t proc proc /proc
grep -qw halljoy-dummy /proc/cmdline || exit 1
trap 'rc=$?; if [ "$rc" != 0 ]; then echo DEVICE_CHECK=FAIL; dmesg | tail -n 25; fi; poweroff -f' EXIT
mount -t devtmpfs devtmpfs /dev
mount -t sysfs sysfs /sys
mount -t tmpfs -o mode=1777 tmpfs /tmp
for module in /qa/*.ko; do insmod "$module"; done
set -- /sys/class/udc/*
[ "$#" = 1 ]
case "$1" in /sys/class/udc/dummy_udc.*) ;; *) exit 1 ;; esac
udc=$(basename "$1")
mount -t configfs none /sys/kernel/config
parent=/sys/kernel/config/usb_gadget/halljoy
mkdir "$parent"
cd "$parent"
model=$(cat /qa/halljoy-fixture)
serial=HJ-TEST
revision=0x0100
echo 0x19f5 >idVendor
case "$model" in
    HERO84) echo 0x372e >idVendor; echo 0x103e >idProduct; analog=1 ;;
    MAD68Dual) echo 0x28e9 >idVendor; echo 0x3265 >idProduct; analog=1 ;;
    MAD68ProR) echo 0x373b >idVendor; echo 0x1109 >idProduct; analog=1; revision=0x0103 ;;
    K4) echo 0x3434 >idVendor; echo 0x0e40 >idProduct; analog=1; serial=HJ-TEST-HJO1; revision=0x1212 ;;
    CritHit) echo 0x9054 >idProduct; analog=1 ;;
    NuPhy) echo 0x6113 >idProduct; analog=2 ;;
    Rapid) echo 0x046d >idVendor; echo 0xfdee >idProduct; analog=1 ;;
    *) exit 1 ;;
esac
echo "$revision" >bcdDevice
mkdir strings/0x409 configs/c.1
echo HallJoy >strings/0x409/manufacturer
echo "HallJoy-test-$model" >strings/0x409/product
echo "$serial" >strings/0x409/serialnumber
for desc in /qa/desc?; do
    n=$(echo "$desc" | cut -c9)
    fn=functions/hid.hj$n
    mkdir "$fn"
    echo 0 >"$fn/protocol"
    echo 0 >"$fn/subclass"
    case "$model-$n" in
        NuPhy-0) size=1 ;;
        NuPhy-1|Rapid-0|K4-0|MAD68Dual-0|MAD68ProR-0|HERO84-0) size=8 ;;
        MAD68Dual-2) size=3 ;;
        K4-1) size=32 ;;
        CritHit-2) size=12 ;;
        Rapid-1) size=20 ;;
        *) size=64 ;;
    esac
    echo "$size" >"$fn/report_length"
    cat "$desc" >"$fn/report_desc"
    ln -s "$parent/$fn" "configs/c.1/hid.hj$n"
done
echo "$udc" >UDC
i=0
while [ ! -c "/dev/hidraw$analog" ]; do
    i=$((i+1))
    [ "$i" -lt 100 ]
    sleep 0.1
done
# Only guest-local gadget endpoints are writable to the test account.
chown 65534:65534 /dev/hidg* /dev/snd/seq /dev/snd/timer /dev/uinput
chmod 660 /dev/hidg* /dev/snd/seq /dev/snd/timer /dev/uinput
chmod 600 /dev/hidraw*
case "$(uname -m)" in
    x86_64) loader=ld-linux-x86-64.so.2 ;;
    aarch64) loader=ld-linux-aarch64.so.1 ;;
    *) exit 1 ;;
esac
ld="/qa/glibc/$loader --library-path /qa/glibc"
cd /tmp
su -s /bin/sh nobody -c "$ld /qa/halljoy-linux --diagnose" >/tmp/diag
if [ "$model" = CritHit ]; then
    grep -q 'pid=9054 interface=01 hidraw=denied descriptor=1' /tmp/diag
    if grep -q 'print-hid-rule' /tmp/diag; then exit 1; fi
elif [ "$model" = K4 ]; then
    grep -q 'print-hid-rule 3434:0E40:01' /tmp/diag || { cat /tmp/diag; exit 1; }
    if su -s /bin/sh nobody -c "$ld /qa/halljoy-linux --print-hid-rule 3434:0E40:00" >/tmp/invalid; then
        exit 1
    fi
    [ ! -s /tmp/invalid ]
    su -s /bin/sh nobody -c "$ld /qa/halljoy-linux --print-hid-rule 3434:0E40:01" >/tmp/k4.rules
    grep -q 'ID_USB_REVISION}=="1212"' /tmp/k4.rules
    grep -q 'ID_USB_INTERFACE_NUM}=="01"' /tmp/k4.rules
    if [ -x /qa/udevadm ]; then
        # udevadm test is local to this disposable guest. No login sessions are present.
        mkdir -p /etc/udev/rules.d /run/udev /usr/lib/udev/rules.d
        rule=/etc/udev/rules.d/60-halljoy-k4.rules
        cp /tmp/k4.rules "$rule"
        check_tag() {
            $ld /qa/udevadm test --action=add "/sys/class/hidraw/hidraw$1" >/tmp/udev.log 2>&1 || {
                tail -n 40 /tmp/udev.log; exit 1;
            }
            present=no
            if grep -Eq '^(CURRENT_)?TAGS=.*:uaccess:' /tmp/udev.log; then present=yes; fi
            if [ "$present" != "$2" ]; then tail -n 40 /tmp/udev.log; exit 1; fi
        }
        # Test negatives before positives. udevadm stores historical tags
        # for the lifetime of the kernel device between consecutive tests.
        check_tag 0 no
        sed 's/ID_USB_REVISION}=="1212"/ID_USB_REVISION}=="1213"/' /tmp/k4.rules >"$rule"
        check_tag 1 no
        sed 's/ID_USB_MODEL_ID}=="0e40"/ID_USB_MODEL_ID}=="0e41"/' /tmp/k4.rules >"$rule"
        check_tag 1 no
        cp /tmp/k4.rules "$rule"
        check_tag 1 yes
        echo UDEV_RULE_CHECK=PASS
        if [ -x /qa/halljoy-access ]; then
            # This initramfs has no host mounts or real USB devices. Test a
            # transaction with the actual daemon, not a mock success code.
            rm "$rule"
            mkdir -p /usr/bin /lib64 /run/udev
            for lib in /qa/glibc/*; do ln -s "$lib" "/lib/$(basename "$lib")"; done
            if [ "$(uname -m)" = x86_64 ]; then ln -s "/qa/glibc/$loader" "/lib64/$loader"; fi
            ln -s /qa/udevadm /usr/bin/udevadm
            ln -s /qa/udevadm /usr/bin/systemd-udevd
            # Same input_id builtin used by the distribution's input rules.
            printf '%s\n' 'SUBSYSTEM=="input", IMPORT{builtin}="input_id"' >/etc/udev/rules.d/60-input-id.rules
            /usr/bin/systemd-udevd --daemon --resolve-names=never
            helper=/qa/halljoy-access
            if su -s /bin/sh nobody -c "$helper allow uinput"; then exit 1; fi
            if "$helper" allow uinput hid:3434:0E40:01:1213; then exit 1; fi
            if "$helper" allow hid:3434:0E40:00:1212; then exit 1; fi
            [ -z "$("$helper" --list)" ]
            set -- uinput hid:3434:0E40:01:1212 keyboard:3434:0E40:00:1212
            "$helper" allow "$@"
            "$helper" --list >/tmp/managed
            for grant do grep -Fxq "$grant" /tmp/managed; done
            [ "$(wc -l </tmp/managed)" -eq "$#" ]
            check_tag 0 no
            check_tag 1 yes
            checked_keyboard=0
            for device in /sys/class/misc/uinput /sys/class/input/event*; do
                if [ "$device" != /sys/class/misc/uinput ]; then
                    # The input device version is the HID version. Check
                    # bcdDevice separately through the USB rule above.
                    grep -Eiq '^PRODUCT=3/3434/0?e40/[0-9a-f]+$' "$device/device/uevent" || continue
                    checked_keyboard=1
                fi
                $ld /qa/udevadm test --action=add "$device" >/tmp/device.log 2>&1
                grep -Eq '^(CURRENT_)?TAGS=.*:uaccess:' /tmp/device.log || {
                    tail -n 40 /tmp/device.log; exit 1;
                }
            done
            [ "$checked_keyboard" = 1 ]
            "$helper" remove "$@"
            [ -z "$("$helper" --list)" ]
            [ -f /etc/udev/rules.d/60-input-id.rules ]
            echo ACCESS_HELPER_CHECK=PASS
        fi
    fi
fi
if [ "$model" = Rapid ] || [ "$model" = K4 ] || [ "$model" = HERO84 ] || [ "$model" = MAD68Dual ]; then
    chown 65534:65534 "/dev/hidraw$analog"
    chmod 600 "/dev/hidraw$analog"
else
    chmod 444 "/dev/hidraw$analog"
fi
su -s /bin/sh nobody -c "$ld /qa/halljoy-linux --diagnose" >/tmp/diag
cat /tmp/diag
if grep -q 'print-hid-rule' /tmp/diag; then exit 1; fi
if [ "$model" = CritHit ]; then
    grep -q 'pid=9054 interface=01 hidraw=read_only descriptor=1' /tmp/diag
    test=usb_fixture_analog_input
elif [ "$model" = MAD68Dual ]; then
    grep -q 'pid=3265 interface=01 hidraw=rw descriptor=1' /tmp/diag
    grep -q 'pid=3265 interface=02 hidraw=denied descriptor=1' /tmp/diag
    chmod 444 /dev/hidraw2
    # The guard re-execs current_exe(). Use the normal ELF interpreter path
    # inside this disposable initramfs so that it points to the app itself.
    case "$(uname -m)" in
        x86_64) lib=/lib64 ;;
        aarch64) lib=/lib ;;
    esac
    mkdir -p "$lib"
    ln -s "/qa/glibc/$loader" "$lib/$loader"
    test=usb_fixture_mad68dual
elif [ "$model" = MAD68ProR ]; then
    grep -q 'pid=1109 interface=01 hidraw=read_only descriptor=1' /tmp/diag
    test=usb_fixture_mad68pr
elif [ "$model" = HERO84 ]; then
    grep -q 'pid=103E interface=01 hidraw=rw descriptor=1' /tmp/diag
    test=usb_fixture_hero84
elif [ "$model" = Rapid ]; then
    grep -q 'pid=FDEE interface=01 hidraw=rw descriptor=1' /tmp/diag
    test=usb_fixture_logitech_v2
elif [ "$model" = K4 ]; then
    grep -q 'pid=0E40 interface=01 hidraw=rw descriptor=1' /tmp/diag
    test=usb_fixture_k4
    if [ -f /qa/android-usb ]; then
        # The activity supplies a user-approved USB descriptor on Android.
        # Expose only our dummy gadget to the guest's unprivileged user.
        for item in /sys/bus/usb/devices/*; do
            [ -r "$item/product" ] && [ "$(cat "$item/product")" = HallJoy-test-K4 ] || continue
            [ "$(cat "$item/idVendor")" = 3434 ] && [ "$(cat "$item/idProduct")" = 0e40 ]
            node=$(printf '/dev/bus/usb/%03d/%03d' "$(cat "$item/busnum")" "$(cat "$item/devnum")")
            [ -c "$node" ]
            chown 65534:65534 "$node"
            chmod 600 "$node"
            ln -s "$node" /tmp/approved-usb
        done
        [ -c /tmp/approved-usb ]
        test=android_usb_host_k4
    fi
else
    grep -q 'pid=6113 interface=02 hidraw=read_only descriptor=1' /tmp/diag
    test=usb_fixture_nuphy_gamepad
fi
if [ "$test" = usb_fixture_k4 ]; then
    # Deliberately revoke only this virtual keyboard and virtual uinput.
    # The unprivileged application must distinguish the two failures, then
    # recover without restarting as the test parent restores each grant.
    chown 0:0 /dev/hidraw1 /dev/uinput
    chmod 600 /dev/hidraw1 /dev/uinput
    : >/tmp/test-permissions
fi
(
    if [ "$test" = usb_fixture_k4 ]; then
        for item in uinput hidraw1; do
            while [ ! -e "/tmp/grant-$item" ]; do sleep 0.05; done
            chown 65534:65534 "/dev/$item"
        done
    fi
    while [ ! -f /tmp/disconnect ]; do
        if [ -f /qa/suspend-cycle ] && [ -f /tmp/request-suspend ] && [ ! -f /tmp/woke ]; then
            # This is the disposable guest's PID 1 helper after dummy UDC verification.
            [ "$model" = CritHit ] && grep -qw halljoy-dummy /proc/cmdline || exit 1
            grep -qw mem /sys/power/state
            alarm=/sys/class/rtc/rtc0/wakealarm
            echo 0 >"$alarm"
            echo +6 >"$alarm"
            echo mem >/sys/power/state
            : >/tmp/woke
        fi
        for f in /dev/input/event*; do
            if [ -c "$f" ]; then chmod 644 "$f" 2>/dev/null || true; fi
        done
        sleep 0.05
    done
    echo "" >"$parent/UDC"
) &
helper=$!
su -s /bin/sh nobody -c "HALLJOY_VIRTUAL_USB_TEST=1 $ld /qa/suite --ignored $test --test-threads=1 --nocapture"
wait "$helper"
if [ "$model" = CritHit ]; then
    su -s /bin/sh nobody -c "HALLJOY_VIRTUAL_ALSA_TEST=1 ALSA_CONFIG_PATH=/qa/alsa.conf $ld /qa/suite --ignored alsa_fixture --test-threads=1 --nocapture"
fi
echo "DEVICE_CHECK=PASS $model"
