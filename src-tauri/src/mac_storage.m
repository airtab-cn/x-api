#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <xpc/xpc.h>

static const size_t max_message = 80 * 1024 * 1024;

typedef void (*request_handler)(void *, const uint8_t *, size_t, xpc_object_t);

int xapi_storage_serve(const char *name, const char *requirement, request_handler handle, void *context) {
    xpc_connection_t listener = xpc_connection_create_mach_service(
        name, NULL, XPC_CONNECTION_MACH_SERVICE_LISTENER);
    if (!listener || xpc_connection_set_peer_code_signing_requirement(listener, requirement)) {
        return 1;
    }
    xpc_connection_set_event_handler(listener, ^(xpc_object_t peer) {
        if (xpc_get_type(peer) != XPC_TYPE_CONNECTION) return;
        if (xpc_connection_set_peer_code_signing_requirement(peer, requirement)) {
            xpc_connection_cancel(peer);
            return;
        }
        xpc_connection_set_event_handler(peer, ^(xpc_object_t event) {
            if (xpc_get_type(event) != XPC_TYPE_DICTIONARY) return;
            xpc_object_t reply = xpc_dictionary_create_reply(event);
            if (reply == NULL) return;
            size_t length = 0;
            const uint8_t *data = xpc_dictionary_get_data(event, "message", &length);
            if (data != NULL && length <= max_message) handle(context, data, length, reply);
            xpc_connection_send_message(peer, reply);
        });
        xpc_connection_activate(peer);
    });
    xpc_connection_activate(listener);
    dispatch_main();
}

void xapi_storage_reply(xpc_object_t reply, const uint8_t *data, size_t length) {
    if (length <= max_message) xpc_dictionary_set_data(reply, "message", data, length);
}

int xapi_storage_call(
    const char *name, const char *requirement,
    const uint8_t *input, size_t input_len, uint64_t timeout_secs,
    uint8_t **output, size_t *output_len
) {
    if (input_len > max_message) return 1;
    xpc_connection_t peer = xpc_connection_create_mach_service(name, NULL, 0);
    if (!peer || xpc_connection_set_peer_code_signing_requirement(peer, requirement)) return 2;
    xpc_connection_set_event_handler(peer, ^(xpc_object_t event) {});
    xpc_connection_activate(peer);
    xpc_object_t message = xpc_dictionary_create(NULL, NULL, 0);
    xpc_dictionary_set_data(message, "message", input, input_len);
    dispatch_semaphore_t wait = dispatch_semaphore_create(0);
    __block xpc_object_t response = NULL;
    xpc_connection_send_message_with_reply(peer, message, dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0),
        ^(xpc_object_t event) {
            response = event;
            dispatch_semaphore_signal(wait);
        });
    long expired = dispatch_semaphore_wait(wait, dispatch_time(DISPATCH_TIME_NOW, timeout_secs * NSEC_PER_SEC));
    xpc_connection_cancel(peer);
    if (expired || response == NULL || xpc_get_type(response) != XPC_TYPE_DICTIONARY) return 3;
    const void *data = xpc_dictionary_get_data(response, "message", output_len);
    if (!data || *output_len > max_message) return 4;
    *output = malloc(*output_len);
    if (!*output) return 5;
    memcpy(*output, data, *output_len);
    return 0;
}
