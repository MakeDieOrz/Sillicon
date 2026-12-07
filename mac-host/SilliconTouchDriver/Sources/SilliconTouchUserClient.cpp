// SPDX-License-Identifier: Apache-2.0 OR LicenseRef-Sillicon-Commercial

#include <DriverKit/DriverKit.h>
#include <DriverKit/IOMemoryDescriptor.h>
#include <DriverKit/OSData.h>

#include "SilliconTouchDriver.h"
#include "SilliconTouchUserClient.h"
#include "SilliconTouchWire.h"

struct SilliconTouchUserClient_IVars {
    SilliconTouchDriver* ownerDriver;
};

static kern_return_t handleSubmitFrameStatic(
    OSObject* target,
    void* /*reference*/,
    IOUserClientMethodArguments* arguments
) {
    auto* client = OSDynamicCast(SilliconTouchUserClient, target);
    if (client == nullptr || arguments == nullptr) {
        return kIOReturnBadArgument;
    }

    if (arguments->structureInput != nullptr) {
        if (arguments->structureInput->getLength() != sizeof(SilliconTouchFrameWire)) {
            return kIOReturnBadArgument;
        }
        const auto* frame = reinterpret_cast<const SilliconTouchFrameWire*>(
            arguments->structureInput->getBytesNoCopy()
        );
        return client->submitTouchFrame(frame);
    }

    return kIOReturnBadArgument;
}

kern_return_t SilliconTouchUserClient::submitTouchFrame(const SilliconTouchFrameWire* frame) {
    if (ivars == nullptr || ivars->ownerDriver == nullptr) {
        return kIOReturnNotReady;
    }
    return ivars->ownerDriver->dispatchTouchFrame(frame);
}

bool SilliconTouchUserClient::init() {
    if (!super::init()) {
        return false;
    }
    ivars = IONewZero(SilliconTouchUserClient_IVars, 1);
    return ivars != nullptr;
}

void SilliconTouchUserClient::free() {
    if (ivars != nullptr) {
        ivars->ownerDriver = nullptr;
        IOSafeDeleteNULL(ivars, SilliconTouchUserClient_IVars, 1);
    }
    super::free();
}

kern_return_t IMPL(SilliconTouchUserClient, Start) {
    kern_return_t kr = Start(provider, SUPERDISPATCH);
    if (kr != kIOReturnSuccess) {
        return kr;
    }
    ivars->ownerDriver = OSDynamicCast(SilliconTouchDriver, provider);
    if (ivars->ownerDriver == nullptr) {
        return kIOReturnUnsupported;
    }
    RegisterService();
    return kIOReturnSuccess;
}

kern_return_t IMPL(SilliconTouchUserClient, Stop) {
    if (ivars != nullptr) {
        ivars->ownerDriver = nullptr;
    }
    return Stop(provider, SUPERDISPATCH);
}

static const IOUserClientMethodDispatch kSubmitFrameDispatch = {
    .function = &handleSubmitFrameStatic,
    .checkCompletionExists = 0,
    .checkScalarInputCount = 0,
    .checkStructureInputSize = sizeof(SilliconTouchFrameWire),
    .checkScalarOutputCount = 0,
    .checkStructureOutputSize = 0,
};

kern_return_t SilliconTouchUserClient::ExternalMethod(
    uint64_t selector,
    IOUserClientMethodArguments* arguments,
    const IOUserClientMethodDispatch* /*dispatch*/,
    OSObject* /*target*/,
    void* reference
) {
    if (ivars == nullptr || ivars->ownerDriver == nullptr || arguments == nullptr) {
        return kIOReturnNotReady;
    }

    if (selector == SILLICON_TOUCH_SELECTOR_SUBMIT_FRAME) {
        return super::ExternalMethod(
            selector,
            arguments,
            &kSubmitFrameDispatch,
            this,
            reference
        );
    }

    if (selector == SILLICON_TOUCH_SELECTOR_GET_STATUS) {
        SilliconTouchStatusWire status {};
        ivars->ownerDriver->fillStatus(&status);
        OSData* outData = OSData::withBytes(&status, sizeof(status));
        if (outData == nullptr) {
            return kIOReturnNoMemory;
        }
        arguments->structureOutput = outData;
        return kIOReturnSuccess;
    }

    return kIOReturnUnsupported;
}
