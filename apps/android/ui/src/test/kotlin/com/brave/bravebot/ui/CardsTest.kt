// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CardAnswers as BoundAnswers
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChangeLine
import uniffi.bravebot_session_bindings.Confidentiality
import uniffi.bravebot_session_bindings.Integrity
import uniffi.bravebot_session_bindings.Intent
import uniffi.bravebot_session_bindings.LabelAxes
import uniffi.bravebot_session_bindings.NotHereReason
import uniffi.bravebot_session_bindings.RemarkCard
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.WayOut
import uniffi.bravebot_session_bindings.TrustCard
import uniffi.bravebot_session_bindings.WriteCard

private val said = FakeSaid()

private const val FSI = "\u2068"
private const val PDI = "\u2069"

private fun write(
    untrusted: Boolean = false,
    changes: List<ChangeLine> = listOf(ChangeLine.Added(outside("a line"))),
    credentials: List<List<Segment>> = emptyList(),
    lineEndings: List<Segment>? = null,
    writtenSinceCheckout: Boolean = false,
    remark: RemarkCard? = null,
    hidden: ULong = 0uL,
    hiddenNote: List<Segment>? = null,
) = WriteCard(
    intent = Intent.CREATE,
    path = outside("notes.md"),
    existing = false,
    added = 1uL,
    removed = 0uL,
    exact = true,
    changes = changes,
    credentials = credentials,
    lineEndings = lineEndings,
    writtenSinceCheckout = writtenSinceCheckout,
    remark = remark,
    untrusted = untrusted,
    hidden = hidden,
    hiddenNote = hiddenNote,
)

private fun card(
    body: CardBody,
    offered: Boolean = true,
    enabled: Boolean = true,
    afterReading: Boolean = false,
    yesEnabled: Boolean = true,
) = ScreenCard(3uL, 1uL, body, BoundAnswers(offered, enabled, afterReading, yesEnabled))

private fun CardState.words() = lines.map { it.runs.plain() }

class CardsTest {
    /**
     * A write must say what it writes and what it does to the file before anything else, since the
     * person is asked to approve exactly that.
     */
    @Test
    fun aWriteSaysWhatIsAskedWhereItWritesAndWhatItDoesToTheFile() {
        val state = cardOf(card(CardBody.Write(write())), said)
        assertEquals("asked:WRITE", state.title.plain())
        assertEquals(
            listOf(
                "intent:CREATE",
                "label:WRITE_PATH",
                "${FSI}notes.md$PDI",
                "label:WRITE_EFFECT",
                "effect:false",
                "counts:1/0/true",
                "${FSI}a line$PDI",
            ),
            state.words(),
        )
        assertEquals(1uL, state.request)
    }

    /**
     * Text the agent read from outside and then wrote must say so on the card, or a person weighs a
     * write of unvetted words as the model's own work.
     */
    @Test
    fun aWriteOfUntrustedTextSaysSoAndIsMarkedForTheCardsBorder() {
        val state = cardOf(card(CardBody.Write(write(untrusted = true))), said)
        assertTrue(state.untrusted)
        assertTrue("label:UNTRUSTED_HEADING" in state.words())
        assertTrue("label:UNTRUSTED_DETAIL" in state.words())
        assertFalse(cardOf(card(CardBody.Write(write())), said).untrusted)
    }

    /** Only what the write has to say is drawn, so a card does not carry empty headings. */
    @Test
    fun aHeadingForCredentialsLineEndingsHiddenCharactersOrARemarkIsDrawnOnlyWhenThereIsOne() {
        val plain = cardOf(card(CardBody.Write(write())), said).words()
        for (heading in listOf("label:CREDENTIALS", "label:LINE_ENDINGS", "label:SINCE_CHECKOUT", "hidden:1", "remark:2")) {
            assertFalse(heading, heading in plain)
        }
        val full = cardOf(
            card(
                CardBody.Write(
                    write(
                        credentials = listOf(outside("a key")),
                        lineEndings = outside("CRLF"),
                        writtenSinceCheckout = true,
                        hidden = 1uL,
                        hiddenNote = outside("a joiner"),
                        remark = RemarkCard(
                            listOf(outside("looks fine")),
                            2uL,
                            outside("(U,pub)"),
                            LabelAxes(Integrity.UNTRUSTED, Confidentiality.PUBLIC),
                        ),
                    ),
                ),
            ),
            said,
        ).words()
        for (heading in listOf("label:CREDENTIALS", "label:LINE_ENDINGS", "label:SINCE_CHECKOUT", "hidden:1", "remark:2")) {
            assertTrue(heading, heading in full)
        }
        assertTrue("${FSI}a key$PDI" in full && "${FSI}CRLF$PDI" in full && "${FSI}a joiner$PDI" in full)
    }

    /**
     * A change is drawn on a ground of what was done to it, and the colour is not read out, so each
     * changed line also carries its words for a screen reader.
     */
    @Test
    fun eachLineOfAChangeSaysWhatWasDoneToItInWordsAndBySpreadingNothingElse() {
        val state = cardOf(
            card(
                CardBody.Write(
                    write(
                        changes = listOf(
                            ChangeLine.Kept(outside("same")),
                            ChangeLine.Removed(outside("old")),
                            ChangeLine.Added(outside("new")),
                            ChangeLine.Elided(12uL),
                        ),
                    ),
                ),
            ),
            said,
        )
        val changes = state.lines.takeLast(4)
        assertEquals(listOf(Change.None, Change.Removed, Change.Added, Change.None), changes.map { it.change })
        assertEquals("kept:${FSI}same$PDI", changes[0].description)
        assertEquals("removed:${FSI}old$PDI", changes[1].description)
        assertEquals("added:${FSI}new$PDI", changes[2].description)
        assertEquals("elided:12", changes[3].runs.plain())
        assertNull(changes[3].description)
    }

    /**
     * The presenter holds the yes shut until the card is read to its end, and the card must say
     * why, so a person does not think the control is broken.
     */
    @Test
    fun aYesThatWaitsForTheReadingSaysWhyAndOpensWhenThePresenterSaysSo() {
        val waiting = cardOf(card(CardBody.Write(write()), afterReading = true, yesEnabled = false), said).answers
        assertEquals("label:SCROLL", waiting.scrollHint?.plain())
        assertFalse(waiting.yesEnabled)
        val open = cardOf(card(CardBody.Write(write()), afterReading = true, yesEnabled = true), said).answers
        assertNull(open.scrollHint)
        assertTrue(open.yesEnabled)
        assertEquals("label:APPROVE_WRITE", open.approve?.plain())
        assertEquals("label:REJECT", open.reject.plain())
    }

    /**
     * An answer the presenter does not offer must not be drawn, so a person is never given a
     * control that does nothing.
     */
    @Test
    fun noAnswerIsDrawnWhereThePresenterOffersNone() {
        val answers = cardOf(card(CardBody.Write(write()), offered = false), said).answers
        assertFalse(answers.offered)
        assertNull(answers.approve)
        assertNull(answers.scrollHint)
    }

    /**
     * Only a write is drawn whole here. Another kind of question is named and offers no answer,
     * since a card this screen cannot show must not be answered blind.
     */
    @Test
    fun aQuestionOfAnotherKindIsNamedAndOffersNoAnswer() {
        val state = cardOf(card(CardBody.Ask(emptyList(), false)), said)
        assertEquals("asked:ASK", state.title.plain())
        assertEquals(2, state.lines.size)
        assertFalse(state.answers.offered)
        assertNull(state.answers.approve)
        assertNotNull(state.request)
    }

    /** A yes held shut because an answer is in flight or the app is in the background is not waiting for reading. */
    @Test
    fun aYesHeldShutForAnotherReasonDoesNotAskForReading() {
        val answers = cardOf(
            card(CardBody.Write(write()), enabled = false, afterReading = true, yesEnabled = false),
            said,
        ).answers
        assertNull(answers.scrollHint)
    }

    /** A card that offers no answer says why and what the person can do. */
    @Test
    fun aCardThatOffersNoAnswerSaysWhyAndWhatToDo() {
        val notHere = cardOf(
            card(CardBody.NotHere(AskedKind.RUN, NotHereReason.ON_THE_COMPUTER, WayOut.ANOTHER_DEVICE), offered = false),
            said,
        )
        assertEquals(listOf("nothere:ON_THE_COMPUTER", "wayout:ANOTHER_DEVICE"), notHere.words())
        val ask = cardOf(card(CardBody.Ask(emptyList(), false)), said)
        assertEquals(listOf("nothere:NOT_THIS_DEVICE", "wayout:CANCEL_THE_TURN"), ask.words())
    }

    /** No turn has started while trust is asked, so its way out is a new session, not a cancel. */
    @Test
    fun aTrustCardThisScreenDoesNotDrawSaysToStartANewSession() {
        val trust = cardOf(card(CardBody.Trust(TrustCard(emptyList(), null, null)), offered = false), said)
        assertEquals(listOf("nothere:NOT_THIS_DEVICE", "wayout:NEW_SESSION"), trust.words())
    }
}
