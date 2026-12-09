# Import Plausible Analytics data

Bring your Plausible history into Virling, so dashboard ranges before you added the Virling script still show your traffic. There is no Plausible sign-in: you export a zip of CSV files and import the folder.

If you are moving over now, set up tracking first with the [Quickstart](../quickstart.md) or [Switch in two minutes](switch.md), then import. The import keeps only days before Virling's first tracked visit, so doing it in this order means no day is counted twice.

## Export from Plausible

1. In Plausible, open the site's settings. Under **Imports & Exports**, in **Export Data**, click **Export to CSV**. Plausible's guide: [export stats](https://plausible.io/docs/export-stats).
2. When the email arrives, download the zip and unzip it. The folder holds files such as `imported_visitors_20240101_20241231.csv`.

## Import

Add the site to Virling first, then stop the server and run:

```sh
virling import-plausible example.com ./plausible-export
```

Then start the server again. The import prints how many daily rows it kept.

## What is imported

Virling reads five files from the folder, by name. Each needs a `date` column, and Virling reads `visitors`, `visits` and `pageviews` from each:

| File | Also reads | Shows in |
| --- | --- | --- |
| `imported_visitors_*.csv` | | Visitors, visits and the daily chart |
| `imported_sources_*.csv` | `source`, `referrer`, `utm_source`, `utm_medium` | Channels and referrers |
| `imported_pages_*.csv` | `page` | Pages |
| `imported_locations_*.csv` | `country` | Countries |
| `imported_devices_*.csv` | `device` | Devices |

- **Channels** are worked out from the UTM medium and source and the referrer's host with Virling's own [channel rules](../attribution/channels.md), so they can differ from Plausible's grouping. When a row has no referrer, its source name is used in its place, and `Direct / None` counts as direct.
- **Visitors** come from each file. **Visits** come from the visitors file only, for the totals. **Pageviews** are read and kept, but no report shows them yet.
- A missing file is skipped, and its reports show tracked visits only. A missing or empty number counts as zero.

Ignored columns include `bounces`, `visit_duration`, `hostname`, `region`, `city`, `utm_campaign`, `utm_content` and `utm_term`. So bounce rate, visit duration, regions, cities and campaigns come from tracked visits only.

Ignored files: every other file in the export, such as browsers, operating systems, entry and exit pages, and custom events or goals. Plausible has no payment data, so no revenue is imported.

## How imported days show

- Imported visitors and visits are added to the totals, to the daily chart and to the previous period you compare against. The hourly chart of a single day shows tracked visits only.
- In a breakdown, an imported row adds visitors to the matching row, or shows on its own with no revenue.
- Imported visitors are summed day by day, so a person who visited on two days counts twice over a longer range.
- **Filters show tracked visits only.** A filter on a channel, page or country leaves imported traffic out, since the export has no per-visit detail.
- **Payments are only credited to tracked visits.** Imported days have no visitors to match, so attribution, revenue per visitor and conversion use tracked visits only, and visitor lists, journeys, goals and funnels leave imported days out.

The rules are the same as for the [Google Analytics import](import-google-analytics.md).

## Where imported and tracked days meet

The import keeps only days before the first day Virling tracked an event for the site. From that day on, the dashboard shows tracked visits, so a day is never counted twice. A range that spans both shows imported days, then tracked days.

The cut is made when you run the import. If you import before the Virling script has tracked anything, every day in the export is kept, including the day you then add the script. To avoid that, add the script first, or run the import again once tracking has started.

## Run an import again

Run the same command again, with a new export or the same folder. Each run replaces all imported history for the site, from Plausible or Google Analytics, so nothing is added twice.

All files of one kind in the folder are read together. Put two exports in one folder only if their date ranges do not overlap, or the shared days are summed.

## Fix a failed import

- **`no imported_*.csv files in ./plausible-export`.** The folder holds none of the five files above. Point the command at the unzipped folder, not the zip or a parent folder. Names must start with `imported_` and end in `.csv`.
- **`no site example.com; add it first`.** Add the site in the app or with `add-site`, using the same domain.
- **`Imported 0 daily rows for example.com.`** Every day in the export is on or after the first day Virling tracked, so none were kept. Export a range that ends the day before you added the Virling script.

Uploading an export in site settings is <span class="na">Not available yet</span>.

## Common questions

### Does the import bring in revenue, goals or campaigns?

No. Plausible exports no payment data, and Virling skips the goals file and the campaign columns. Revenue, goals and campaigns come from tracked visits only.

### Do I need Plausible's ClickHouse database?

No. Virling reads only the CSV export and never connects to Plausible or its database, so the steps are the same for Plausible's hosted service and a self-hosted Plausible Community Edition. Virling keeps its data in its own [data folder](../self-host/data.md) and needs no ClickHouse or Postgres.

### How far back can I import?

As far back as your export goes. Every day before Virling's first tracked event is kept.

### Will any day be counted twice?

No. Days from the first tracked event onward come from tracked visits only, and each run replaces the earlier import.

### Why do my channel numbers differ from Plausible?

Virling groups sources with its own [channel rules](../attribution/channels.md), from the UTM medium and source and the referrer's host. A source Plausible puts in one channel can land in another.
