#include "selector.hpp"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <string>

namespace instar {
    namespace {
        constexpr unsigned int DEPTH_LIMIT = 64;

        bool is_digit(char character) {
            return character >= '0' && character <= '9';
        }

        bool is_start(char character) {
            return (character >= 'a' && character <= 'z') || (character >= 'A' && character <= 'Z') || character == '_';
        }

        bool is_part(char character) {
            return is_start(character) || is_digit(character) || character == '-';
        }

        bool is_space(char character) {
            return character == ' ' || character == '\t' || character == '\n' || character == '\r';
        }

        bool is_scalar(char character) {
            return is_part(character) || character == '.' || character == '+';
        }

        std::optional<double> number(std::string_view token) {
            if (token.empty() || (!is_digit(token.front()) && token.front() != '-' && token.front() != '.')) {
                return std::nullopt;
            }

            const std::string text(token);
            char *end = nullptr;
            const double value = std::strtod(text.c_str(), &end);

            return end == text.c_str() + text.size() && std::isfinite(value) ? std::optional(value) : std::nullopt;
        }

        class Reader {
        public:
            explicit Reader(std::string_view text) : rest(text) {}

            std::optional<Alternatives> read() {
                Alternatives alternatives;
                skip();

                if (rest.empty() || (list(0, true, &alternatives) && rest.empty())) {
                    return alternatives;
                }

                return std::nullopt;
            }

        private:
            template <typename Test> std::string_view take_while(Test test) {
                const auto end = std::find_if_not(rest.begin(), rest.end(), test);
                const auto taken = rest.substr(0, static_cast<std::size_t>(end - rest.begin()));
                rest.remove_prefix(taken.size());

                return taken;
            }

            bool take(char character) {
                if (rest.empty() || rest.front() != character) {
                    return false;
                }

                rest.remove_prefix(1);

                return true;
            }

            void skip() {
                take_while(is_space);
            }

            std::string_view name() {
                return !rest.empty() && is_start(rest.front()) ? take_while(is_part) : std::string_view{};
            }

            bool list(unsigned int depth, bool can_start_with_combinator, Alternatives *alternatives) {
                do {
                    skip();

                    if (can_start_with_combinator) {
                        combinator();
                    }

                    std::vector<std::string_view> classes;

                    do {
                        classes.clear();

                        if (!compound(depth, classes)) {
                            return false;
                        }
                    } while (combinator());

                    if (alternatives) {
                        alternatives->push_back(std::move(classes));
                    }
                } while (take(','));

                return true;
            }

            bool combinator() {
                if (!take('>')) {
                    return false;
                }

                take('>');
                skip();

                return true;
            }

            bool compound(unsigned int depth, std::vector<std::string_view> &classes) {
                for (bool is_empty = true;; is_empty = false) {
                    if (take('.') || take('#')) {
                        if (name().empty()) {
                            return false;
                        }
                    } else if (take('[')) {
                        if (!comparison()) {
                            return false;
                        }
                    } else if (take(':')) {
                        if (!function(depth)) {
                            return false;
                        }
                    } else if (const auto found = name(); !found.empty()) {
                        classes.push_back(found);
                    } else {
                        return !is_empty;
                    }

                    skip();
                }
            }

            bool comparison() {
                skip();
                const bool is_attribute = take('$');

                if (name().empty()) {
                    return false;
                }

                skip();

                if (is_attribute && take(']')) {
                    return true;
                }

                if (!take('=')) {
                    return false;
                }

                skip();

                if (!value()) {
                    return false;
                }

                skip();

                return take(']');
            }

            bool value() {
                if (take('"')) {
                    take_while([](char character) {
                        return character != '"' && character != '\\' && static_cast<unsigned char>(character) >= ' ';
                    });

                    return take('"');
                }

                const auto token = take_while(is_scalar);

                return !token.empty() &&
                       (std::all_of(token.begin(), token.end(), is_part) || number(token).has_value());
            }

            bool function(unsigned int depth) {
                const auto called = name();

                if (depth == DEPTH_LIMIT || !take('(')) {
                    return false;
                }

                skip();

                if (called == "in-radius") {
                    const auto radius = number(take_while(is_scalar));
                    skip();

                    if (!radius || *radius < 0 || !take(',')) {
                        return false;
                    }
                } else if (called != "has" && called != "not") {
                    return false;
                }

                return list(depth + 1, called != "not", nullptr) && take(')');
            }

            std::string_view rest;
        };
    }

    std::optional<Alternatives> read_selector(std::string_view text) {
        return Reader(text).read();
    }
}
