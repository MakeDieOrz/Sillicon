// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial
// Clean-room virtual multi-touch digitizer wire & USB HID 1.11 descriptor contract.

#ifndef SILLICON_TOUCH_WIRE_H
#define SILLICON_TOUCH_WIRE_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SILLICON_TOUCH_SERVICE_NAME        "SilliconTouchDriver"
#define SILLICON_TOUCH_MAGIC               0x53495443u /* "SITC" */
#define SILLICON_TOUCH_VERSION             1u
#define SILLICON_TOUCH_MAX_CONTACTS        10u
#define SILLICON_TOUCH_SELECTOR_SUBMIT_FRAME 0u
#define SILLICON_TOUCH_SELECTOR_GET_STATUS   1u
#define SILLICON_TOUCH_HID_REPORT_ID_INPUT   0x01u
#define SILLICON_TOUCH_HID_REPORT_ID_FEATURE 0x02u
#define SILLICON_TOUCH_HID_REPORT_BYTES    82u

#define SILLICON_TOUCH_FLAG_TIP_SWITCH     0x01u
#define SILLICON_TOUCH_FLAG_IN_RANGE       0x02u

typedef struct __attribute__((packed)) SilliconTouchContactWire {
    uint8_t  contact_id;
    uint8_t  flags;      /* bit0=tip_switch, bit1=in_range */
    uint16_t x_logical;  /* 0..32767 */
    uint16_t y_logical;  /* 0..32767 */
    uint16_t pressure;   /* 0..1023 */
    int8_t   x_tilt_deg;
    int8_t   y_tilt_deg;
} SilliconTouchContactWire;

typedef struct __attribute__((packed)) SilliconTouchFrameWire {
    uint32_t                 magic;
    uint16_t                 version;
    uint16_t                 contact_count;
    uint64_t                 window_id;
    uint64_t                 timestamp_ns;
    SilliconTouchContactWire contacts[SILLICON_TOUCH_MAX_CONTACTS];
} SilliconTouchFrameWire;

typedef struct __attribute__((packed)) SilliconTouchStatusWire {
    uint32_t magic;
    uint16_t version;
    uint16_t active_digitizer;
    uint64_t frames_dispatched;
    uint64_t contacts_dispatched;
} SilliconTouchStatusWire;

#define SILLICON_TOUCH_FINGER_DESC(idx) \
    0x09, 0x22,       /* Usage (Finger) */ \
    0xA1, 0x02,       /* Collection (Logical) */ \
    0x09, 0x42,       /*   Usage (Tip Switch) */ \
    0x15, 0x00,       /*   Logical Minimum (0) */ \
    0x25, 0x01,       /*   Logical Maximum (1) */ \
    0x75, 0x01,       /*   Report Size (1) */ \
    0x95, 0x01,       /*   Report Count (1) */ \
    0x81, 0x02,       /*   Input (Data,Var,Abs) */ \
    0x09, 0x32,       /*   Usage (In Range) */ \
    0x95, 0x01,       /*   Report Count (1) */ \
    0x81, 0x02,       /*   Input (Data,Var,Abs) */ \
    0x75, 0x06,       /*   Report Size (6) - padding */ \
    0x95, 0x01,       /*   Report Count (1) */ \
    0x81, 0x03,       /*   Input (Const,Var,Abs) */ \
    0x09, 0x51,       /*   Usage (Contact Identifier) */ \
    0x26, 0xFF, 0x00, /*   Logical Maximum (255) */ \
    0x75, 0x08,       /*   Report Size (8) */ \
    0x95, 0x01,       /*   Report Count (1) */ \
    0x81, 0x02,       /*   Input (Data,Var,Abs) */ \
    0x05, 0x01,       /*   Usage Page (Generic Desktop) */ \
    0x09, 0x30,       /*   Usage (X) */ \
    0x09, 0x31,       /*   Usage (Y) */ \
    0x15, 0x00,       /*   Logical Minimum (0) */ \
    0x26, 0xFF, 0x7F, /*   Logical Maximum (32767) */ \
    0x35, 0x00,       /*   Physical Minimum (0) */ \
    0x46, 0xE8, 0x03, /*   Physical Maximum (1000) */ \
    0x75, 0x10,       /*   Report Size (16) */ \
    0x95, 0x02,       /*   Report Count (2) */ \
    0x81, 0x02,       /*   Input (Data,Var,Abs) */ \
    0x05, 0x0D,       /*   Usage Page (Digitizers) */ \
    0x09, 0x30,       /*   Usage (Tip Pressure) */ \
    0x15, 0x00,       /*   Logical Minimum (0) */ \
    0x26, 0xFF, 0x03, /*   Logical Maximum (1023) */ \
    0x35, 0x00,       /*   Physical Minimum (0) */ \
    0x46, 0xFF, 0x03, /*   Physical Maximum (1023) */ \
    0x75, 0x10,       /*   Report Size (16) */ \
    0x95, 0x01,       /*   Report Count (1) */ \
    0x81, 0x02,       /*   Input (Data,Var,Abs) */ \
    0xC0              /* End Collection (Finger) */

static const uint8_t SILLICON_TOUCH_HID_DESCRIPTOR[] = {
    0x05, 0x0D,       /* Usage Page (Digitizers) */
    0x09, 0x04,       /* Usage (Touch Screen) */
    0xA1, 0x01,       /* Collection (Application) */
    0x85, SILLICON_TOUCH_HID_REPORT_ID_INPUT,
    SILLICON_TOUCH_FINGER_DESC(0),
    SILLICON_TOUCH_FINGER_DESC(1),
    SILLICON_TOUCH_FINGER_DESC(2),
    SILLICON_TOUCH_FINGER_DESC(3),
    SILLICON_TOUCH_FINGER_DESC(4),
    SILLICON_TOUCH_FINGER_DESC(5),
    SILLICON_TOUCH_FINGER_DESC(6),
    SILLICON_TOUCH_FINGER_DESC(7),
    SILLICON_TOUCH_FINGER_DESC(8),
    SILLICON_TOUCH_FINGER_DESC(9),
    0x05, 0x0D,       /* Usage Page (Digitizers) */
    0x09, 0x54,       /* Usage (Contact Count) */
    0x15, 0x00,       /* Logical Minimum (0) */
    0x25, 0x0A,       /* Logical Maximum (10) */
    0x75, 0x08,       /* Report Size (8) */
    0x95, 0x01,       /* Report Count (1) */
    0x81, 0x02,       /* Input (Data,Var,Abs) */
    0x85, SILLICON_TOUCH_HID_REPORT_ID_FEATURE,
    0x09, 0x55,       /* Usage (Contact Count Maximum) */
    0x15, 0x00,       /* Logical Minimum (0) */
    0x25, 0x0A,       /* Logical Maximum (10) */
    0x75, 0x08,       /* Report Size (8) */
    0x95, 0x01,       /* Report Count (1) */
    0xB1, 0x02,       /* Feature (Data,Var,Abs) */
    0xC0              /* End Collection (Application) */
};

static inline size_t sillicon_touch_encode_hid_report(
    const SilliconTouchFrameWire* frame,
    uint8_t out_report[SILLICON_TOUCH_HID_REPORT_BYTES]
) {
    if (out_report == NULL) {
        return 0;
    }
    memset(out_report, 0, SILLICON_TOUCH_HID_REPORT_BYTES);
    out_report[0] = (uint8_t)SILLICON_TOUCH_HID_REPORT_ID_INPUT;
    if (frame == NULL) {
        return SILLICON_TOUCH_HID_REPORT_BYTES;
    }
    uint16_t count = frame->contact_count;
    if (count > SILLICON_TOUCH_MAX_CONTACTS) {
        count = SILLICON_TOUCH_MAX_CONTACTS;
    }
    for (uint16_t i = 0; i < count; ++i) {
        const SilliconTouchContactWire* c = &frame->contacts[i];
        size_t base = 1u + ((size_t)i * 8u);
        uint16_t x = c->x_logical > 32767u ? 32767u : c->x_logical;
        uint16_t y = c->y_logical > 32767u ? 32767u : c->y_logical;
        uint16_t p = c->pressure > 1023u ? 1023u : c->pressure;
        out_report[base + 0] = c->flags & (SILLICON_TOUCH_FLAG_TIP_SWITCH | SILLICON_TOUCH_FLAG_IN_RANGE);
        out_report[base + 1] = c->contact_id;
        out_report[base + 2] = (uint8_t)(x & 0xFFu);
        out_report[base + 3] = (uint8_t)((x >> 8) & 0xFFu);
        out_report[base + 4] = (uint8_t)(y & 0xFFu);
        out_report[base + 5] = (uint8_t)((y >> 8) & 0xFFu);
        out_report[base + 6] = (uint8_t)(p & 0xFFu);
        out_report[base + 7] = (uint8_t)((p >> 8) & 0xFFu);
    }
    out_report[81] = (uint8_t)count;
    return SILLICON_TOUCH_HID_REPORT_BYTES;
}

#ifdef __cplusplus
}
#endif

#endif /* SILLICON_TOUCH_WIRE_H */
