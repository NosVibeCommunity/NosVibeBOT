#include <windows.h>

#include "api/api.hpp"

namespace nosvibebot::api {

void register_client_api(Router& router) {
    router.add("client.ping", [started_at = GetTickCount64()](const nlohmann::json&) -> nlohmann::json {
        return {{"uptimeMs", GetTickCount64() - started_at}};
    });
}

}  // namespace nosvibebot::api
