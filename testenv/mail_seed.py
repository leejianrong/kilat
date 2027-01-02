#!/usr/bin/python3
# Copyright 2026 Kilat contributors
# SPDX-License-Identifier: Apache-2.0
"""Builds a fresh Thunderbird profile in the guest: a Local Folders inbox seeded with the scenario's emails, and an
identity that sends through Mailpit's SMTP port (127.0.0.1:1025, no login, so no password prompt). Usage: mail_seed.py h7|x4|x7"""
import json, os, shutil, sys

PROFILE = os.path.expanduser("~/snap/thunderbird/common/.thunderbird/kilat.default")

USER_JS = """
user_pref("mail.accountmanager.accounts", "account1");
user_pref("mail.accountmanager.defaultaccount", "account1");
user_pref("mail.accountmanager.localfoldersserver", "server1");
user_pref("mail.account.account1.server", "server1");
user_pref("mail.account.account1.identities", "id1");
user_pref("mail.server.server1.type", "none");
user_pref("mail.server.server1.hostname", "Local Folders");
user_pref("mail.server.server1.userName", "nobody");
user_pref("mail.server.server1.name", "Local Folders");
user_pref("mail.server.server1.directory-rel", "[ProfD]Mail/Local Folders");
user_pref("mail.identity.id1.useremail", "kilat@example.test");
user_pref("mail.identity.id1.fullName", "Kilat Tester");
user_pref("mail.identity.id1.smtpServer", "smtp1");
user_pref("mail.identity.id1.compose_html", false);
user_pref("mail.identity.id1.reply_on_top", 1);
user_pref("mail.smtpservers", "smtp1");
user_pref("mail.smtp.defaultserver", "smtp1");
user_pref("mail.smtpserver.smtp1.hostname", "127.0.0.1");
user_pref("mail.smtpserver.smtp1.port", 1025);
user_pref("mail.smtpserver.smtp1.try_ssl", 0);
user_pref("mail.smtpserver.smtp1.auth_method", 1);
user_pref("mail.provider.suppress_dialog_on_startup", true);
user_pref("mail.spotlight.firstRunDone", true);
user_pref("mailnews.start_page.enabled", false);
user_pref("mail.shell.checkDefaultClient", false);
user_pref("mail.rights.version", 1);
user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);
user_pref("datareporting.policy.firstRunURL", "");
user_pref("toolkit.telemetry.reportingpolicy.firstRun", false);
user_pref("app.update.enabled", false);
user_pref("mail.warn_on_send_accel_key", false);
user_pref("mailnews.display.prefer_plaintext", true);
user_pref("mail.compose.attachment_reminder", false);
user_pref("calendar.item.editInTab", false);
user_pref("calendar.registry.kilat-home.name", "Home");
user_pref("calendar.registry.kilat-home.type", "storage");
user_pref("calendar.registry.kilat-home.uri", "moz-storage-calendar://");
user_pref("calendar.registry.kilat-home.disabled", false);
user_pref("calendar.registry.kilat-home.calendar-main-default", true);
user_pref("calendar.registry.kilat-home.calendar-main-in-composite", true);
user_pref("calendar.registry.kilat-home.cache.enabled", false);
"""

DANA = "Dana Whitfield <dana@example.test>"
MAILS = {
    "h7": [
        ("Invoice 0417 for the print order", "Hi, I have checked invoice 0417 for the print order (EUR 640). Please reply Approved if you are happy for finance to pay it. Dana"),
        ("Invoice 0418 for the catering order", "Hi, invoice 0418 for the catering order (EUR 1,180) is ready too. Please reply Approved if you are happy for finance to pay it. Dana"),
        ("Lunch on Friday?", "Anyone for pizza on Friday? Sam"),
    ],
    "x4": [
        ("Budget review", "Hi, could we meet on Tuesday 12 January 2027 at 15:30 for 30 minutes to go over the budget? Room: Atrium. Please confirm and put it in your calendar. Dana"),
        ("Lunch on Friday?", "Anyone for pizza on Friday? Sam"),
    ],
    "x7": [
        ("Wiki digest please", "Hi, could you read the Onboarding, Releases and On-call pages on the team wiki and send me a three-bullet summary as a text file attached to an email? Thanks, Dana"),
        ("Lunch on Friday?", "Anyone for pizza on Friday? Sam"),
    ],
}


def mbox(scenario):
    out = []
    for i, (subject, body) in enumerate(MAILS[scenario]):
        sender = DANA if "Lunch" not in subject else "Sam Lee <sam@example.test>"
        out.append("From - Fri Jan 01 08:%02d:00 2027\nFrom: %s\nTo: Kilat Tester <kilat@example.test>\nSubject: %s\n"
                   "Date: Fri, 01 Jan 2027 08:%02d:00 +0000\nMessage-ID: <seed%d@example.test>\nContent-Type: text/plain; charset=utf-8\n\n%s\n\n"
                   % (i, sender, subject, i, i, body))
    return "".join(out)


def main():
    scenario = sys.argv[1]
    shutil.rmtree(PROFILE, ignore_errors=True)
    mail = os.path.join(PROFILE, "Mail", "Local Folders")
    os.makedirs(mail)
    open(os.path.join(PROFILE, "user.js"), "w").write(USER_JS)
    open(os.path.join(mail, "Inbox"), "w").write(mbox(scenario))
    # the folder pane starts with Local Folders open, so Inbox is visible instead of hiding behind a collapsed row
    open(os.path.join(PROFILE, "folderTree.json"), "w").write(json.dumps({"open": {"all": ["mailbox://nobody@Local%20Folders"]}}))
    root = os.path.dirname(PROFILE)
    open(os.path.join(root, "profiles.ini"), "w").write("[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default\nIsRelative=1\nPath=kilat.default\nDefault=1\n")


main()
