# Correcting OCR text

Call `get_page` with `include_words` to get the word ids, and read the low-confidence words
against the scan with `get_block_image` before touching any of them.

Then send the page's corrections in one `change_word_texts` call, each with a `wconf`
saying how sure of that reading you are: 100 where the scan is plain, lower where the word
is damaged, so that the figure a later reader sorts by still means something. Left out, the
word keeps Tesseract's figure, which measures how sure it was of the text you have just
replaced and so says nothing about the new one.

Retype what the page actually says, and nothing else. A word you corrected into what the
sentence ought to say reads perfectly and is wrong forever, because nobody downstream has
any reason to doubt it.

Where the scan is genuinely unreadable, leave the word as it is and tell the user which one
it was -- a visible OCR error is a thing they can fix, a confident guess is not. In a long
run, file it as a work item of kind `interpret_word` instead, with an excerpt of the
surrounding text; their answer comes back as a reply on that item. But do not make hundreds of such work items. The user can only be expected to handle the most difficult ones. Otherwise, talk with the user and make a plan together.

`remove_items` with kind `word` is for words the recogniser made out of specks and stains,
not for words it misread. Removing the last child of an element removes that element too,
and it cascades, so read what the answer reports under `cascaded`: every id you held before
the call is stale after it.
