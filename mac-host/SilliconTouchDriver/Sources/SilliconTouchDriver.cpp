// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial

#include <DriverKit/DriverKit.h>
#include <DriverKit/IOBufferMemoryDescriptor.h>
#include <DriverKit/OSCollections.h>
#include <DriverKit/OSData.h>
#include <DriverKit/OSDictionary.h>
#include <DriverKit/OSNumber.h>
#include <DriverKit/OSString.h>
#include <HIDDriverKit/HIDDriverKit.h>
#include <HIDDriverKit/IOHIDDeviceKeys.h>
#include <time.h>

#include "SilliconTouchDriver.h"
#include "SilliconTouchWire.h"

struct SilliconTouchDriver_IVars {
    IOBufferMemoryDescriptor* reportBuffer;
    uint8_t* reportBytes;
    uint64_t reportLength;
    uint64_t framesDispatched;
    uint64_t contactsDispatched;
    bool activeDigitizer;
};

bool SilliconTouchDriver::init() {
    if (!super::init()) {
        return false;
    }
    ivars = IONewZero(SilliconTouchDriver_IVars, 1);
    return ivars != nullptr;
}

void SilliconTouchDriver::free() {
    if (ivars != nullptr) {
        OSSafeReleaseNULL(ivars->reportBuffer);
        ivars->reportBytes = nullptr;
        ivars->reportLength = 0;
        IOSafeDeleteNULL(ivars, SilliconTouchDriver_IVars, 1);
    }
    super::free();
}

bool SilliconTouchDriver::handleStart(IOService* provider) {
    if (!super::handleStart(provider)) {
        return false;
    }

    kern_return_t kr = IOBufferMemoryDescriptor::Create(
        kIOMemoryDirectionInOut,
        SILLICON_TOUCH_HID_REPORT_BYTES,
        0,
        &ivars->reportBuffer
    );
    if (kr != kIOReturnSuccess || ivars->reportBuffer == nullptr) {
        return false;
    }
    if (ivars->reportBuffer->SetLength(SILLICON_TOUCH_HID_REPORT_BYTES) != kIOReturnSuccess) {
        OSSafeReleaseNULL(ivars->reportBuffer);
        return false;
    }

    IOAddressSegment seg {};
    if (ivars->reportBuffer->GetAddressRange(&seg) != kIOReturnSuccess ||
        seg.length < SILLICON_TOUCH_HID_REPORT_BYTES) {
        OSSafeReleaseNULL(ivars->reportBuffer);
        return false;
    }
    ivars->reportBytes = reinterpret_cast<uint8_t*>(seg.address);
    ivars->reportLength = SILLICON_TOUCH_HID_REPORT_BYTES;
    ivars->activeDigitizer = true;

    RegisterService();
    return true;
}

kern_return_t IMPL(SilliconTouchDriver, Stop) {
    if (ivars != nullptr) {
        ivars->activeDigitizer = false;
    }
    return Stop(provider, SUPERDISPATCH);
}

OSDictionary* SilliconTouchDriver::newDeviceDescription() {
    OSDictionary* dict = OSDictionary::withCapacity(10);
    if (dict == nullptr) {
        return nullptr;
    }

    auto setNum = [dict](const char* key, uint64_t val, size_t bits) {
        if (OSNumber* num = OSNumber::withNumber(val, bits)) {
            dict->setObject(key, num);
            num->release();
        }
    };
    auto setStr = [dict](const char* key, const char* val) {
        if (OSString* str = OSString::withCString(val)) {
            dict->setObject(key, str);
            str->release();
        }
    };

    setNum(kIOHIDVendorIDKey, 0x16C0u, 32);
    setNum(kIOHIDProductIDKey, 0x27D1u, 32);
    setNum(kIOHIDVersionNumberKey, SILLICON_TOUCH_VERSION, 32);
    setNum(kIOHIDPrimaryUsagePageKey, 0x0Du, 32);
    setNum(kIOHIDPrimaryUsageKey, 0x04u, 32);
    setNum(kIOHIDReportIntervalKey, 8000u, 32);
    setStr(kIOHIDTransportKey, "Virtual");
    setStr(kIOHIDManufacturerKey, "Sillicon");
    setStr(kIOHIDProductKey, "Sillicon Virtual Multi-Touch Digitizer");
    setStr(kIOHIDSerialNumberKey, "SILLICON-TOUCH-001");

    return dict;
}

OSData* SilliconTouchDriver::newReportDescriptor() {
    return OSData::withBytes(
        SILLICON_TOUCH_HID_DESCRIPTOR,
        static_cast<uint32_t>(sizeof(SILLICON_TOUCH_HID_DESCRIPTOR))
    );
}

kern_return_t IMPL(SilliconTouchDriver, NewUserClient) {
    (void)type;
    IOService* created = nullptr;
    kern_return_t kr = Create(this, "UserClientProperties", &created);
    if (kr != kIOReturnSuccess || created == nullptr) {
        return kr != kIOReturnSuccess ? kr : kIOReturnNoResources;
    }
    *userClient = OSDynamicCast(IOUserClient, created);
    if (*userClient == nullptr) {
        created->release();
        return kIOReturnUnsupported;
    }
    return kIOReturnSuccess;
}

kern_return_t SilliconTouchDriver::dispatchTouchFrame(const SilliconTouchFrameWire* frame) {
    if (ivars == nullptr || !ivars->activeDigitizer || ivars->reportBuffer == nullptr ||
        ivars->reportBytes == nullptr || frame == nullptr) {
        return kIOReturnNotReady;
    }
    if (frame->magic != SILLICON_TOUCH_MAGIC || frame->version != SILLICON_TOUCH_VERSION) {
        return kIOReturnBadArgument;
    }

    size_t reportBytes = sillicon_touch_encode_hid_report(frame, ivars->reportBytes);
    if (reportBytes != SILLICON_TOUCH_HID_REPORT_BYTES) {
        return kIOReturnBadArgument;
    }

    uint64_t ts = frame->timestamp_ns;
    if (ts == 0) {
        ts = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    }
    kern_return_t kr = handleReport(
        ts,
        ivars->reportBuffer,
        static_cast<uint32_t>(SILLICON_TOUCH_HID_REPORT_BYTES),
        kIOHIDReportTypeInput,
        0
    );
    if (kr == kIOReturnSuccess) {
        ivars->framesDispatched += 1;
        uint16_t count = frame->contact_count > SILLICON_TOUCH_MAX_CONTACTS
            ? SILLICON_TOUCH_MAX_CONTACTS
            : frame->contact_count;
        ivars->contactsDispatched += count;
    }
    return kr;
}

void SilliconTouchDriver::fillStatus(SilliconTouchStatusWire* outStatus) {
    if (outStatus == nullptr) {
        return;
    }
    outStatus->magic = SILLICON_TOUCH_MAGIC;
    outStatus->version = SILLICON_TOUCH_VERSION;
    outStatus->active_digitizer = (ivars != nullptr && ivars->activeDigitizer) ? 1u : 0u;
    outStatus->frames_dispatched = ivars != nullptr ? ivars->framesDispatched : 0u;
    outStatus->contacts_dispatched = ivars != nullptr ? ivars->contactsDispatched : 0u;
}
