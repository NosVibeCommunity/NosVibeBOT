#include "api/router.hpp"

#include "error.hpp"

namespace nosvibebot::api {

void Router::add(std::string method, Handler handler, Lane lane) {
    handlers_.insert_or_assign(std::move(method), Entry{std::move(handler), lane});
}

Lane Router::lane(std::string_view method) const {
    const auto entry = handlers_.find(method);
    return entry == handlers_.end() ? Lane::kInline : entry->second.lane;
}

nlohmann::json Router::call(std::string_view method, const nlohmann::json& params) const {
    const auto entry = handlers_.find(method);
    if (entry == handlers_.end()) {
        throw Error(ErrorCode::kUnknownMethod, "unknown method: " + std::string(method));
    }
    return entry->second.handler(params);
}

}  // namespace nosvibebot::api
