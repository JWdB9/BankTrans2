"""Writes assets/demo.csv: two years (2024-2025) of made-up transactions in the ING CSV layout.
All names and account numbers are invented. Run: python tools/make_demo.py"""
import csv, datetime as dt, random, pathlib

random.seed(2024)
ME = "NL00DEMO0000000001"
rows = []

def add(day, name, amount, code, kind, note="", ref=""):
    rows.append((day, name, ref, code, "Bij" if amount > 0 else "Af", abs(amount), kind, note))

def pin(day, name, lo, hi):
    add(day, name, -round(random.uniform(lo, hi), 2), "BA", "Betaalautomaat",
        f"PAS 001 {day:%d-%m-%Y} {random.randint(8, 20):02d}:{random.randint(0, 59):02d}")

shops = ["SUPERMARKT DE HOEK ZWOLLE", "SUPERMARKT CENTRUM ZWOLLE", "VERSMARKT VOORBEELD", "BAKKERIJ VOORBEELD"]
fuel = ["TANKSTATION DE HAAR UTRECHT", "TANKSTATION A28 ZWOLLE"]
MONTHS = ["JANUARI", "FEBRUARI", "MAART", "APRIL", "MEI", "JUNI", "JULI", "AUGUSTUS",
          "SEPTEMBER", "OKTOBER", "NOVEMBER", "DECEMBER"]

for year in (2024, 2025):
    up = 1.0 if year == 2024 else 1.03
    for m in range(1, 13):
        d = lambda day: dt.date(year, m, min(day, 28))
        mon = f"{MONTHS[m - 1]} {year}"
        add(d(25), "WERKGEVER VOORBEELD BV", round(2185.40 * up, 2), "OV", "Overschrijving", f"SALARIS {mon}", "NL00DEMO0000000099")
        if m == 5:
            add(d(24), "WERKGEVER VOORBEELD BV", round(1720.00 * up, 2), "OV", "Overschrijving", f"VAKANTIEGELD {year}", "NL00DEMO0000000099")
        add(d(1), "WOONSTICHTING VOORBEELD", -(725.00 if year == 2024 else 748.20), "IC", "Incasso", f"HUUR {mon}", "NL00DEMO0000000042")
        add(d(3), "ENERGIEBEDRIJF VOORBEELD", -(112.50 if year == 2024 else 98.00), "IC", "Incasso", f"VOORSCHOT {mon}", "NL00DEMO0000000043")
        add(d(2), "ZORGVERZEKERAAR VOORBEELD", -(138.70 if year == 2024 else 146.30), "IC", "Incasso", f"PREMIE {mon}", "NL00DEMO0000000044")
        add(d(5), "INTERNETPROVIDER VOORBEELD", -55.00, "IC", "Incasso", f"INTERNET EN TV {mon}", "NL00DEMO0000000045")
        add(d(6), "MOBIEL VOORBEELD", -17.50, "IC", "Incasso", f"ABONNEMENT {mon}", "NL00DEMO0000000046")
        add(d(12), "STREAMINGDIENST VOORBEELD", -13.99, "IC", "Incasso", "MAANDABONNEMENT", "NL00DEMO0000000047")
        add(d(15), "BANKKOSTEN BETAALPAKKET", -(3.95 if year == 2024 else 4.25), "DV", "Diversen", f"KOSTEN {mon}")
        add(d(26), "SPAARREKENING", -200.00, "GT", "Online bankieren", "MAANDELIJKS SPAREN", "NL00DEMO0000000002")
        for day in sorted(random.sample(range(1, 29), 8)):
            pin(d(day), random.choice(shops), 18, 96)
        for day in sorted(random.sample(range(1, 29), 2)):
            pin(d(day), random.choice(fuel), 45, 78)
        pin(d(random.randint(1, 28)), "DROGIST VOORBEELD", 8, 35)
        add(d(random.randint(1, 28)), "GELDAUTOMAAT CENTRUM", -50.00, "GM", "Geldautomaat", "PAS 001")
        if m % 2 == 0:
            pin(d(random.randint(1, 28)), "KAPPER VOORBEELD", 24, 32)
        if m in (3, 6, 9, 12):
            pin(d(random.randint(1, 28)), "RESTAURANT VOORBEELD", 45, 110)
        if m == 3:
            add(d(28), "GEMEENTE VOORBEELD", -(312.40 if year == 2024 else 329.90), "IC", "Incasso", f"GEMEENTELIJKE BELASTINGEN {year}", "NL00DEMO0000000050")
        if m == 4:
            add(d(20), "WATERSCHAP VOORBEELD", -(198.60 if year == 2024 else 207.15), "IC", "Incasso", f"WATERSCHAPSBELASTING {year}", "NL00DEMO0000000051")
        if m == 6:
            add(d(14), "BELASTINGDIENST", 312.00 if year == 2024 else 188.00, "OV", "Overschrijving", f"TERUGGAAF INKOMSTENBELASTING {year - 1}", "NL00DEMO0000000052")
        if m == 10:
            add(d(10), "AUTOGARAGE VOORBEELD", -(387.25 if year == 2024 else 412.80), "BA", "Betaalautomaat", "ONDERHOUDSBEURT")

# holidays and one-off purchases
add(dt.date(2024, 7, 13), "VAKANTIEPARK VOORBEELD", -1240.00, "GT", "Online bankieren", "VERBLIJF 13-07 T/M 27-07", "NL00DEMO0000000060")
pin(dt.date(2024, 7, 20), "CAMPINGWINKEL VOORBEELD", 40, 80)
add(dt.date(2024, 11, 29), "ELEKTRONICA VOORBEELD", -649.00, "BA", "Betaalautomaat", "LAPTOP")
add(dt.date(2025, 3, 8), "MEUBELWINKEL VOORBEELD", -389.00, "BA", "Betaalautomaat", "BUREAUSTOEL")
add(dt.date(2025, 6, 2), "VLIEGTICKETS VOORBEELD", -486.40, "GT", "Online bankieren", "2 TICKETS RETOUR", "NL00DEMO0000000061")
add(dt.date(2025, 6, 21), "HOTEL VOORBEELD", -920.00, "BA", "Betaalautomaat", "VERBLIJF 7 NACHTEN")
add(dt.date(2025, 12, 18), "SPEELGOEDWINKEL VOORBEELD", -84.95, "BA", "Betaalautomaat", "CADEAUS")

rows.sort(key=lambda r: r[0], reverse=True)
out = pathlib.Path(__file__).resolve().parent.parent / "assets" / "demo.csv"
with open(out, "w", newline="", encoding="utf-8") as f:
    w = csv.writer(f, quoting=csv.QUOTE_ALL, lineterminator="\n")
    w.writerow(["Datum", "Naam / Omschrijving", "Rekening", "Tegenrekening", "Code", "Af Bij", "Bedrag (EUR)", "MutatieSoort", "Mededelingen"])
    for day, name, ref, code, ab, amt, kind, note in rows:
        w.writerow([f"{day:%Y%m%d}", name, ME, ref, code, ab, f"{amt:.2f}".replace(".", ","), kind, note])
total = sum(a if ab == "Bij" else -a for _, _, _, _, ab, a, _, _ in rows)
print(len(rows), f"{total:.2f}")
