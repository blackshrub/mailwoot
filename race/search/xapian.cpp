// The same race for Xapian, which KMail searches with. `race-search mails <count> <folder>` writes the mails and what is typed.
// g++ -O3 -o xapian xapian.cpp -lxapian && ./xapian <folder>
#include <xapian.h>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <fstream>
#include <set>
#include <string>
#include <vector>
static double now() { return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now().time_since_epoch()).count(); }
template <class F> static void words(const std::string &text, F each) {
    std::string word;
    for (char c : text) {
        if (isalnum((unsigned char)c)) word += tolower(c);
        else if (!word.empty()) { each(word.substr(0, 40)); word.clear(); }
    }
    if (!word.empty()) each(word.substr(0, 40));
}
int main(int, char **a) {
    std::string dir = a[1], line;
    std::vector<std::string> mails, typed;
    for (std::ifstream in(dir + "/mails.txt"); getline(in, line);) mails.push_back(line);
    for (std::ifstream in(dir + "/typed.txt"); getline(in, line);) typed.push_back(line);
    double t = now();
    {
        Xapian::WritableDatabase db(dir + "/xapian", Xapian::DB_CREATE_OR_OVERWRITE);
        for (auto &mail : mails) {
            Xapian::Document doc;
            words(mail, [&](const std::string &word) { doc.add_boolean_term(word); });
            db.add_document(doc);
        }
        db.commit();
        db.compact(dir + "/packed");
    }
    double built = now() - t;
    Xapian::Database db(dir + "/packed");
    std::vector<std::pair<double, std::string>> times;
    size_t all = 0;
    for (auto &text : typed) {
        std::vector<double> best;
        size_t found = 0;
        for (int n = 0; n < 5; n++) {
            double start = now();
            std::vector<Xapian::Query> parts;
            words(text, [&](const std::string &word) { parts.emplace_back(Xapian::Query::OP_WILDCARD, word, 0, Xapian::Query::WILDCARD_LIMIT_ERROR, Xapian::Query::OP_OR); });
            Xapian::Enquire ask(db);
            ask.set_weighting_scheme(Xapian::BoolWeight());
            ask.set_query(Xapian::Query(Xapian::Query::OP_AND, parts.begin(), parts.end()));
            found = ask.get_mset(0, db.get_doccount()).size();
            best.push_back(now() - start);
        }
        std::sort(best.begin(), best.end());
        times.emplace_back(best[2], text);
        all += found;
    }
    for (auto &[ms, text] : times) fprintf(stderr, "Xapian\t%s\t%.4f\n", text.c_str(), ms);
    std::sort(times.begin(), times.end());
    auto at = [&](double p) { return times[std::min(times.size() - 1, size_t(times.size() * p))].first; };
    printf("Xapian                 built in %7.0f ms  per key: median %7.2f  p95 %7.2f  worst %7.2f ms ('%s')  found in all %zu\n", built, at(.5), at(.95), times.back().first, times.back().second.c_str(), all);
}
