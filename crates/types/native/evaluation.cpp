#include "evaluation.hpp"

#include "Luau/Compiler.h"
#include "Luau/JsonEmitter.h"
#include "flags.hpp"
#include "lua.h"
#include "lualib.h"

#include <chrono>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>

namespace instar {
    namespace {
        using Clock = std::chrono::steady_clock;

        constexpr std::chrono::seconds TIME_LIMIT{2};
        constexpr int NESTING_LIMIT = 64;

        void interrupt(lua_State *state, int collection) {
            if (collection < 0 &&
                Clock::now() > *static_cast<const Clock::time_point *>(lua_callbacks(state)->userdata)) {
                luaL_error(state, "Configuration took longer than %d seconds.", static_cast<int>(TIME_LIMIT.count()));
            }
        }

        std::string_view text(lua_State *state, int index) {
            std::size_t length = 0;
            const char *data = lua_tolstring(state, index, &length);

            return {data, length};
        }

        void write(Luau::Json::JsonEmitter &emitter, lua_State *state, int depth);

        void write_table(Luau::Json::JsonEmitter &emitter, lua_State *state, int depth) {
            if (depth > NESTING_LIMIT || !lua_checkstack(state, 3)) {
                throw std::runtime_error("Configuration tables are nested too deeply.");
            }

            const int length = lua_objlen(state, -1);
            int count = 0;
            lua_pushnil(state);

            while (lua_next(state, -2) != 0) {
                if (length == 0 && lua_type(state, -2) != LUA_TSTRING) {
                    throw std::runtime_error(
                        "Keys of configuration tables must be strings, or numbers that count from 1."
                    );
                }

                ++count;
                lua_pop(state, 1);
            }

            if (length > 0) {
                if (count != length) {
                    throw std::runtime_error("Configuration tables must be lists or have a name for every value.");
                }

                auto array = emitter.writeArray();

                for (int index = 1; index <= length; ++index) {
                    lua_rawgeti(state, -1, index);
                    emitter.writeComma();
                    write(emitter, state, depth);
                    lua_pop(state, 1);
                }

                return;
            }

            auto object = emitter.writeObject();
            lua_pushnil(state);

            while (lua_next(state, -2) != 0) {
                emitter.writeComma();
                Luau::Json::write(emitter, text(state, -2));
                emitter.writeRaw(':');
                write(emitter, state, depth);
                lua_pop(state, 1);
            }
        }

        void write(Luau::Json::JsonEmitter &emitter, lua_State *state, int depth) {
            switch (lua_type(state, -1)) {
            case LUA_TNUMBER:
                Luau::Json::write(emitter, lua_tonumber(state, -1));
                break;

            case LUA_TSTRING:
                Luau::Json::write(emitter, text(state, -1));
                break;

            case LUA_TBOOLEAN:
                Luau::Json::write(emitter, lua_toboolean(state, -1) != 0);
                break;

            case LUA_TTABLE:
                write_table(emitter, state, depth + 1);
                break;

            default:
                throw std::runtime_error("Configuration values must be strings, numbers, booleans, or tables.");
            }
        }
    }

    rust::String evaluate(rust::Str source) {
        reset_flags();

        const std::unique_ptr<lua_State, void (*)(lua_State *)> owner{luaL_newstate(), lua_close};
        lua_State *state = owner.get();
        luaL_openlibs(state);
        luaL_sandbox(state);

        const auto bytecode = Luau::compile(std::string(source));

        if (luau_load(state, "=config", bytecode.data(), bytecode.size(), 0) != 0) {
            throw std::runtime_error(std::string(text(state, -1)));
        }

        auto deadline = Clock::now() + TIME_LIMIT;
        lua_callbacks(state)->userdata = &deadline;
        lua_callbacks(state)->interrupt = interrupt;

        const auto status = lua_resume(state, nullptr, 0);

        if (status == LUA_YIELD || status == LUA_BREAK) {
            throw std::runtime_error("Configuration execution cannot yield.");
        }

        if (status != LUA_OK) {
            const auto *message = lua_tostring(state, -1);
            throw std::runtime_error(message ? message : "Configuration failed.");
        }

        if (lua_gettop(state) != 1 || lua_type(state, -1) != LUA_TTABLE) {
            throw std::runtime_error("Configuration must return one table.");
        }

        Luau::Json::JsonEmitter emitter;
        write(emitter, state, 0);

        return emitter.str();
    }
}
